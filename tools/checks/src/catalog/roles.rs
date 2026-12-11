//! What the application role is and what it can become: never a superuser, never able to bypass
//! row-level security, and never a member of a role that is one or that owns a table.

use sqlx::Row;

use crate::error::CheckError;

use super::database::{Database, database_failed};
use super::params::Params;
use super::{Finding, finding};

/// The roles the application role can act as through membership, other than itself, that are a
/// superuser, bypass row-level security or own a relation.
const PRIVILEGED_MEMBERSHIPS: &str = "
    SELECT r.rolname::text FROM pg_roles r
    WHERE r.rolname <> $1 AND pg_has_role($1, r.oid, 'MEMBER')
      AND (r.rolsuper OR r.rolbypassrls OR EXISTS (SELECT 1 FROM pg_class c WHERE c.relowner = r.oid
           AND c.relnamespace NOT IN (SELECT oid FROM pg_namespace WHERE nspname IN ('pg_catalog', 'information_schema'))))
    ORDER BY 1";

pub async fn run(database: &Database, params: &Params) -> Result<Vec<Finding>, CheckError> {
    let mut found = attributes(database, params).await?;
    let app = &params.application_role;
    let roles: Vec<String> = sqlx::query_scalar(PRIVILEGED_MEMBERSHIPS)
        .bind(app)
        .fetch_all(&database.admin)
        .await
        .map_err(database_failed)?;
    found.extend(roles.into_iter().map(|role| {
        finding(
            "application-role-membership",
            format!("{app} can act as {role}, which owns tables or bypasses row-level security"),
        )
    }));
    Ok(found)
}

async fn attributes(database: &Database, params: &Params) -> Result<Vec<Finding>, CheckError> {
    let app = &params.application_role;
    let row = sqlx::query("SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = $1")
        .bind(app)
        .fetch_one(&database.admin)
        .await
        .map_err(database_failed)?;
    let (superuser, bypass): (bool, bool) = (
        row.try_get(0).map_err(database_failed)?,
        row.try_get(1).map_err(database_failed)?,
    );
    let mut found = Vec::new();
    if superuser {
        found.push(finding(
            "application-role-superuser",
            format!("{app} is a superuser"),
        ));
    }
    if bypass {
        found.push(finding(
            "application-role-bypassrls",
            format!("{app} can bypass row-level security"),
        ));
    }
    Ok(found)
}
