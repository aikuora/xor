//! What the catalog says about each table, role and privilege once the migrations ran.

use sqlx::Row;

use crate::error::CheckError;

use super::database::{Database, database_failed};
use super::params::Params;
use super::{Finding, finding, roles};

/// sqlx's own bookkeeping, outside row-level security.
pub const MIGRATIONS_TABLE: &str = "_sqlx_migrations";
/// The action record: entries are only appended to, and their content only erased.
pub const RECORD_TABLES: [&str; 2] = ["record_entry", "record_content"];
/// Every table privilege PostgreSQL 18 has.
const ALL_PRIVILEGES: &str =
    "SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER, MAINTAIN";
/// What the application role may not do to the record. MAINTAIN would let it lock the record.
const RECORD_FORBIDDEN: [&str; 6] = [
    "UPDATE",
    "DELETE",
    "TRUNCATE",
    "REFERENCES",
    "TRIGGER",
    "MAINTAIN",
];

/// Policies combine with OR when permissive and with AND when restrictive, so a column isolates
/// the rows the application role sees only when a restrictive policy uses it, or when every
/// permissive policy that applies to the role, directly, through PUBLIC or through a role whose
/// privileges it has (PostgreSQL applies a policy only then), does: one permissive policy without it opens the table. Policies for other roles,
/// such as the retention job's, do not count. `$1` is the application role.
const TABLES: &str = "
    WITH applying AS (
        SELECT p.schemaname, p.tablename, p.permissive,
               coalesce(p.qual, '') || ' ' || coalesce(p.with_check, '') AS expression
        FROM pg_policies p
        WHERE EXISTS (SELECT 1 FROM unnest(p.roles) AS granted
                      WHERE CASE WHEN granted = 'public' THEN true ELSE pg_has_role($1, granted, 'USAGE') END)
    )
    SELECT c.relname::text AS name, c.relrowsecurity AS enabled, c.relrowsecurity AND c.relforcerowsecurity AS forced,
           pg_get_userbyid(c.relowner)::text AS owner,
           EXISTS (SELECT 1 FROM pg_attribute a WHERE a.attrelid = c.oid AND a.attname = 'project_id' AND NOT a.attisdropped) AS has_project,
           EXISTS (SELECT 1 FROM pg_attribute a WHERE a.attrelid = c.oid AND a.attname = 'org_id' AND NOT a.attisdropped) AS has_org,
           (EXISTS (SELECT 1 FROM applying a WHERE a.schemaname = n.nspname AND a.tablename = c.relname
                    AND a.permissive = 'RESTRICTIVE' AND a.expression LIKE '%project_id%')
            OR (EXISTS (SELECT 1 FROM applying a WHERE a.schemaname = n.nspname AND a.tablename = c.relname
                        AND a.permissive = 'PERMISSIVE')
                AND NOT EXISTS (SELECT 1 FROM applying a WHERE a.schemaname = n.nspname AND a.tablename = c.relname
                                AND a.permissive = 'PERMISSIVE' AND a.expression NOT LIKE '%project_id%'))) AS project_policy,
           (EXISTS (SELECT 1 FROM applying a WHERE a.schemaname = n.nspname AND a.tablename = c.relname
                    AND a.permissive = 'RESTRICTIVE' AND a.expression LIKE '%org_id%')
            OR (EXISTS (SELECT 1 FROM applying a WHERE a.schemaname = n.nspname AND a.tablename = c.relname
                        AND a.permissive = 'PERMISSIVE')
                AND NOT EXISTS (SELECT 1 FROM applying a WHERE a.schemaname = n.nspname AND a.tablename = c.relname
                                AND a.permissive = 'PERMISSIVE' AND a.expression NOT LIKE '%org_id%'))) AS org_policy
    FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE c.relkind IN ('r', 'p') AND n.nspname NOT IN ('pg_catalog', 'information_schema') AND n.nspname NOT LIKE 'pg_toast%'
    ORDER BY c.relname";

/// Whether a table's rows are isolated by the operator that runs each project: a restrictive
/// policy that applies to the application role reads `operator_id` from the setting `$3`, or every
/// permissive one does. `$1` is the application role, `$2` the table.
const BY_OPERATOR: &str = "
    WITH applying AS (
        SELECT p.permissive, coalesce(p.qual, '') || ' ' || coalesce(p.with_check, '') AS expression
        FROM pg_policies p
        WHERE p.tablename = $2
          AND EXISTS (SELECT 1 FROM unnest(p.roles) AS granted
                      WHERE CASE WHEN granted = 'public' THEN true ELSE pg_has_role($1, granted, 'USAGE') END)
    ), reads AS (
        SELECT permissive, expression LIKE '%operator_id%' AND strpos(expression, $3) > 0 AS reads
        FROM applying
    )
    SELECT EXISTS (SELECT 1 FROM reads WHERE permissive = 'RESTRICTIVE' AND reads)
        OR (EXISTS (SELECT 1 FROM reads WHERE permissive = 'PERMISSIVE')
            AND NOT EXISTS (SELECT 1 FROM reads WHERE permissive = 'PERMISSIVE' AND NOT reads))";

/// How a table isolates projects, or customer organizations, by its `project_id` or `org_id`.
#[derive(PartialEq, Eq)]
enum Isolation {
    /// It has no such column.
    NoColumn,
    /// It has the column, and a policy uses it.
    Policy,
    /// It has the column, and no policy uses it.
    Unenforced,
}

/// One table as the catalog describes it.
pub struct Table {
    pub name: String,
    owner: String,
    /// Row-level security is enabled.
    enabled: bool,
    /// Row-level security is enabled and forced, even on the table's owner.
    forced: bool,
    project: Isolation,
    org: Isolation,
}

pub async fn tables(database: &Database, app: &str) -> Result<Vec<Table>, CheckError> {
    let rows = sqlx::query(TABLES)
        .bind(app)
        .fetch_all(&database.admin)
        .await
        .map_err(database_failed)?;
    rows.iter()
        .map(|row| {
            Ok(Table {
                name: row.try_get("name").map_err(database_failed)?,
                enabled: row.try_get("enabled").map_err(database_failed)?,
                forced: row.try_get("forced").map_err(database_failed)?,
                owner: row.try_get("owner").map_err(database_failed)?,
                project: isolation(
                    row.try_get("has_project").map_err(database_failed)?,
                    row.try_get("project_policy").map_err(database_failed)?,
                ),
                org: isolation(
                    row.try_get("has_org").map_err(database_failed)?,
                    row.try_get("org_policy").map_err(database_failed)?,
                ),
            })
        })
        .collect()
}

fn isolation(has_column: bool, policy_uses_it: bool) -> Isolation {
    match (has_column, policy_uses_it) {
        (false, _) => Isolation::NoColumn,
        (true, true) => Isolation::Policy,
        (true, false) => Isolation::Unenforced,
    }
}

pub async fn run(database: &Database, params: &Params) -> Result<Vec<Finding>, CheckError> {
    let tables = tables(database, &params.application_role).await?;
    let mut found: Vec<Finding> = tables
        .iter()
        .flat_map(|table| judge_table(table, params))
        .collect();
    for table in tables
        .iter()
        .filter(|table| params.restricted_tables.contains_key(&table.name))
    {
        found.extend(
            restricted_policies(
                database,
                &table.name,
                &params.restricted_tables[&table.name],
            )
            .await?,
        );
    }
    for (table, setting) in &params.operator_tables {
        found.extend(by_operator(database, &params.application_role, (table, setting)).await?);
    }
    found.extend(roles::run(database, params).await?);
    found.extend(views(database).await?);
    found.extend(privileges(database, &params.application_role, &tables).await?);
    Ok(found)
}

/// What the application role holds on sqlx's table and on the record.
async fn privileges(
    database: &Database,
    app: &str,
    tables: &[Table],
) -> Result<Vec<Finding>, CheckError> {
    let mut found = Vec::new();
    if tables.iter().any(|table| table.name == MIGRATIONS_TABLE)
        && has_privilege(database, app, MIGRATIONS_TABLE, ALL_PRIVILEGES).await?
    {
        found.push(finding(
            "migrations-table-privilege",
            format!("{app} has a privilege on {MIGRATIONS_TABLE}"),
        ));
    }
    for table in tables
        .iter()
        .filter(|table| RECORD_TABLES.contains(&table.name.as_str()))
    {
        found.extend(record_privileges(database, app, &table.name).await?);
    }
    Ok(found)
}

fn judge_table(table: &Table, params: &Params) -> Vec<Finding> {
    let name = &table.name;
    if name == MIGRATIONS_TABLE {
        return if table.enabled {
            vec![finding(
                "migrations-table-rls",
                format!("{name} must stay outside row-level security"),
            )]
        } else {
            Vec::new()
        };
    }
    let mut found = Vec::new();
    if !params.restricted_tables.contains_key(name) && table.project == Isolation::NoColumn {
        found.push(finding(
            "missing-project-id",
            format!("{name} has no project_id"),
        ));
    }
    if !table.forced {
        found.push(finding(
            "rls-not-forced",
            format!("{name} does not enable and force row-level security"),
        ));
    }
    // A table isolated by its operator is judged by `by_operator` instead.
    if table.project == Isolation::Unenforced && !params.operator_tables.contains_key(name) {
        found.push(finding(
            "project-id-not-in-policy",
            format!("{name} has project_id but no policy uses it"),
        ));
    }
    if table.org == Isolation::Unenforced {
        found.push(finding(
            "org-id-not-in-policy",
            format!("{name} has org_id but no policy uses it"),
        ));
    }
    if table.owner == params.application_role {
        found.push(finding(
            "application-role-owns-table",
            format!("{name} is owned by the application role"),
        ));
    }
    found
}

/// A table isolated by the operator that runs each project lets the application role see only the
/// current operator's rows.
async fn by_operator(
    database: &Database,
    app: &str,
    (table, setting): (&str, &str),
) -> Result<Option<Finding>, CheckError> {
    let isolated: bool = sqlx::query_scalar(BY_OPERATOR)
        .bind(app)
        .bind(table)
        .bind(setting)
        .fetch_one(&database.admin)
        .await
        .map_err(database_failed)?;
    Ok((!isolated).then(|| {
        finding(
            "operator-id-not-in-policy",
            format!("{table} is isolated by its operator, but no policy reads operator_id from {setting}"),
        )
    }))
}

/// A restricted table is readable only by its own role: no policy names another role or PUBLIC.
async fn restricted_policies(
    database: &Database,
    table: &str,
    role: &str,
) -> Result<Vec<Finding>, CheckError> {
    let rows =
        sqlx::query("SELECT policyname::text, roles::text[] FROM pg_policies WHERE tablename = $1")
            .bind(table)
            .fetch_all(&database.admin)
            .await
            .map_err(database_failed)?;
    let mut found = Vec::new();
    if rows.is_empty() {
        found.push(finding(
            "restricted-table-role",
            format!("{table} has no policy for {role}"),
        ));
    }
    for row in &rows {
        let (policy, roles): (String, Vec<String>) = (
            row.try_get(0).map_err(database_failed)?,
            row.try_get(1).map_err(database_failed)?,
        );
        if roles.iter().any(|granted| granted != role) {
            found.push(finding(
                "restricted-table-role",
                format!(
                    "policy {policy} of {table} allows {} besides {role}",
                    roles.join(", ")
                ),
            ));
        }
    }
    Ok(found)
}

/// A view runs with its owner's rights unless it is a security invoker, and a materialized view
/// keeps a copy of rows outside any policy, so either would show rows row-level security hides.
const BYPASSING_VIEWS: &str = "
    SELECT c.relname::text FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
    WHERE n.nspname NOT IN ('pg_catalog', 'information_schema')
      AND (c.relkind = 'm' OR (c.relkind = 'v' AND NOT coalesce(c.reloptions::text[]
           && ARRAY['security_invoker=true', 'security_invoker=on', 'security_invoker=1'], false)))
    ORDER BY 1";

async fn views(database: &Database) -> Result<Vec<Finding>, CheckError> {
    let names: Vec<String> = sqlx::query_scalar(BYPASSING_VIEWS)
        .fetch_all(&database.admin)
        .await
        .map_err(database_failed)?;
    Ok(names
        .into_iter()
        .map(|name| {
            finding(
                "view-bypasses-rls",
                format!("{name} shows rows without the policies of the tables it reads"),
            )
        })
        .collect())
}

async fn record_privileges(
    database: &Database,
    app: &str,
    table: &str,
) -> Result<Vec<Finding>, CheckError> {
    let mut found = Vec::new();
    for privilege in RECORD_FORBIDDEN {
        let held = if privilege == "UPDATE" {
            has_any_column_update(database, app, table).await?
        } else {
            has_privilege(database, app, table, privilege).await?
        };
        if held {
            found.push(finding(
                "record-privilege",
                format!("{app} holds {privilege} on {table}"),
            ));
        }
    }
    Ok(found)
}

async fn has_privilege(
    database: &Database,
    role: &str,
    table: &str,
    privileges: &str,
) -> Result<bool, CheckError> {
    sqlx::query_scalar("SELECT has_table_privilege($1, $2::regclass, $3)")
        .bind(role)
        .bind(table)
        .bind(privileges)
        .fetch_one(&database.admin)
        .await
        .map_err(database_failed)
}

/// UPDATE can also be granted per column, which `has_table_privilege` does not see.
async fn has_any_column_update(
    database: &Database,
    role: &str,
    table: &str,
) -> Result<bool, CheckError> {
    sqlx::query_scalar("SELECT has_any_column_privilege($1, $2::regclass, 'UPDATE')")
        .bind(role)
        .bind(table)
        .fetch_one(&database.admin)
        .await
        .map_err(database_failed)
}
