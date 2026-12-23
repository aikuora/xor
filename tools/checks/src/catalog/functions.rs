//! The functions that run with their owner's rights instead of their caller's. Only the erasure
//! function, the work functions and the event feed's expiry may. Each work function returns only
//! project ids, is owned by a role that reads nothing but the columns its functions name, and only
//! the application role calls it, as it alone calls the expiry.

use sqlx::Row;

use crate::error::CheckError;

use super::database::{Database, database_failed};
use super::params::{Params, WorkFunction};
use super::{Finding, finding};

/// Every function of the unit's schemas that runs with its owner's rights.
const DEFINERS: &str = "
    SELECT p.proname::text FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
    WHERE p.prosecdef AND n.nspname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1";

/// The work function: its owner, whether it returns a set of ids with its owner's rights, and
/// every role that may execute it, PUBLIC included, as PostgreSQL's defaults grant it.
const WORK_FUNCTION: &str = "
    SELECT pg_get_userbyid(p.proowner)::text AS owner,
           p.prosecdef AND p.proretset AND p.prorettype = 'uuid'::regtype AS returns_ids,
           coalesce((SELECT array_agg(CASE WHEN a.grantee = 0 THEN 'PUBLIC' ELSE pg_get_userbyid(a.grantee)::text END ORDER BY 1)
                     FROM aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) a
                     WHERE a.privilege_type = 'EXECUTE'), '{}') AS callers
    FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace
    WHERE p.proname = $1 AND n.nspname NOT IN ('pg_catalog', 'information_schema')";

/// What the work function's owner can do beyond the function: be a superuser, bypass row-level
/// security, own a relation, or be a role the application role can act as.
const OWNER_POWERS: &str = "
    SELECT r.rolsuper OR r.rolbypassrls AS privileged,
           EXISTS (SELECT 1 FROM pg_class c WHERE c.relowner = r.oid
                   AND c.relnamespace NOT IN (SELECT oid FROM pg_namespace WHERE nspname IN ('pg_catalog', 'information_schema'))) AS owns,
           pg_has_role($2, r.oid, 'MEMBER') AS reachable
    FROM pg_roles r WHERE r.rolname = $1";

/// Every privilege the owner holds on a table or one of its columns, as `table`, `column` (empty
/// for the whole table) and `privilege`.
const OWNER_PRIVILEGES: &str = "
    SELECT c.relname::text, '' AS column, a.privilege_type::text
    FROM pg_class c, aclexplode(c.relacl) a
    WHERE a.grantee = (SELECT oid FROM pg_roles WHERE rolname = $1)
    UNION ALL
    SELECT c.relname::text, t.attname::text, a.privilege_type::text
    FROM pg_attribute t JOIN pg_class c ON c.oid = t.attrelid, aclexplode(t.attacl) a
    WHERE a.grantee = (SELECT oid FROM pg_roles WHERE rolname = $1)
    ORDER BY 1, 2, 3";

pub async fn run(database: &Database, params: &Params) -> Result<Vec<Finding>, CheckError> {
    let work = &params.work_functions;
    let definers: Vec<String> = sqlx::query_scalar(DEFINERS)
        .fetch_all(&database.admin)
        .await
        .map_err(database_failed)?;
    let mut found: Vec<Finding> = definers
        .into_iter()
        .filter(|name| params.erasure_function.as_ref() != Some(name))
        .filter(|name| work.iter().all(|work| *name != work.name))
        .filter(|name| params.expiry_function.as_ref() != Some(name))
        .map(|name| {
            finding(
                "definer-function",
                format!("{name} runs with its owner's rights, and only the erasure, work and expiry functions may"),
            )
        })
        .collect();
    for function in work {
        // Functions that share an owner share what it may read.
        let columns: Vec<&String> = work
            .iter()
            .filter(|other| other.owner == function.owner)
            .flat_map(|other| &other.columns)
            .collect();
        found
            .extend(work_function(database, (function, &columns), &params.application_role).await?);
    }
    if let Some(name) = &params.expiry_function {
        found.extend(expiry_function(database, name, &params.application_role).await?);
    }
    Ok(found)
}

/// The expiry exists and only the application role, or its owner, may execute it.
async fn expiry_function(
    database: &Database,
    name: &str,
    app: &str,
) -> Result<Vec<Finding>, CheckError> {
    let Some(described) = describe(database, name).await? else {
        return Ok(vec![finding(
            "expiry-function-missing",
            format!("the expiry function {name} does not exist"),
        )]);
    };
    Ok(described
        .callers
        .iter()
        .find(|caller| **caller != described.owner && *caller != app)
        .map(|caller| {
            finding(
                "expiry-function-callers",
                format!("{caller} may execute {name}; only {app} may"),
            )
        })
        .into_iter()
        .collect())
}

/// The work function as the catalog describes it.
struct Described {
    owner: String,
    returns_ids: bool,
    callers: Vec<String>,
}

async fn describe(database: &Database, name: &str) -> Result<Option<Described>, CheckError> {
    let Some(row) = sqlx::query(WORK_FUNCTION)
        .bind(name)
        .fetch_optional(&database.admin)
        .await
        .map_err(database_failed)?
    else {
        return Ok(None);
    };
    Ok(Some(Described {
        owner: row.try_get("owner").map_err(database_failed)?,
        returns_ids: row.try_get("returns_ids").map_err(database_failed)?,
        callers: row.try_get("callers").map_err(database_failed)?,
    }))
}

async fn work_function(
    database: &Database,
    (work, columns): (&WorkFunction, &[&String]),
    app: &str,
) -> Result<Vec<Finding>, CheckError> {
    let Some(described) = describe(database, &work.name).await? else {
        return Ok(vec![finding(
            "work-function-missing",
            format!("the work function {} does not exist", work.name),
        )]);
    };
    let mut found = judge(work, &described, app);
    found.extend(owner_powers(database, work, app).await?);
    found.extend(owner_privileges(database, &work.owner, columns).await?);
    Ok(found)
}

fn judge(work: &WorkFunction, described: &Described, app: &str) -> Vec<Finding> {
    let (name, owner) = (&work.name, &described.owner);
    let mut found = Vec::new();
    if !described.returns_ids {
        found.push(finding(
            "work-function-shape",
            format!("{name} must return a set of uuid with its owner's rights"),
        ));
    }
    if *owner != work.owner {
        found.push(finding(
            "work-function-owner",
            format!("{name} is owned by {owner}, not {}", work.owner),
        ));
    }
    let stranger = described
        .callers
        .iter()
        .find(|caller| *caller != owner && *caller != app);
    if let Some(caller) = stranger {
        found.push(finding(
            "work-function-callers",
            format!("{caller} may execute {name}; only {app} may"),
        ));
    }
    found
}

async fn owner_powers(
    database: &Database,
    work: &WorkFunction,
    app: &str,
) -> Result<Vec<Finding>, CheckError> {
    let owner = &work.owner;
    let row = sqlx::query(OWNER_POWERS)
        .bind(owner)
        .bind(app)
        .fetch_one(&database.admin)
        .await
        .map_err(database_failed)?;
    let powers = [
        (
            "privileged",
            "is a superuser or bypasses row-level security",
        ),
        ("owns", "owns a relation"),
        ("reachable", "is a role the application role can act as"),
    ];
    let mut found = Vec::new();
    for (column, what) in powers {
        if row.try_get::<bool, _>(column).map_err(database_failed)? {
            found.push(finding("work-role", format!("{owner} {what}")));
        }
    }
    Ok(found)
}

async fn owner_privileges(
    database: &Database,
    owner: &str,
    columns: &[&String],
) -> Result<Vec<Finding>, CheckError> {
    let rows = sqlx::query(OWNER_PRIVILEGES)
        .bind(owner)
        .fetch_all(&database.admin)
        .await
        .map_err(database_failed)?;
    let mut found = Vec::new();
    for row in &rows {
        let (table, column, privilege): (String, String, String) = (
            row.try_get(0).map_err(database_failed)?,
            row.try_get(1).map_err(database_failed)?,
            row.try_get(2).map_err(database_failed)?,
        );
        let allowed = privilege == "SELECT" && columns.contains(&&column);
        if !allowed {
            let what = if column.is_empty() {
                table
            } else {
                format!("{table}.{column}")
            };
            found.push(finding(
                "work-role-privilege",
                format!("{owner} holds {privilege} on {what}"),
            ));
        }
    }
    Ok(found)
}
