//! Where a project's admins come from, in PostgreSQL: a team project's from `claimed_admin`, each
//! row the last role claim of the team issuer that named the project, and any other's from
//! `project_admin`, each row an invitation redeemed. Which source counts is `project.team`, read in
//! the same query, so no caller chooses it.

use sqlx::PgConnection;

use crate::database::{StoreError, Work, in_project, unknown};
use crate::ids::ProjectId;

/// The role a project admin's invitation names in its row.
pub const INVITED_ROLE: &str = "project_admin";

/// Whether the project is a team project; `false` for one that does not exist.
pub async fn is_team(connection: &mut PgConnection) -> Result<bool, StoreError> {
    let team: Option<bool> = sqlx::query_scalar("SELECT team FROM project")
        .fetch_optional(connection)
        .await?;
    Ok(team.unwrap_or(false))
}

/// Whether the person `issuer` vouched for as `subject` is a project admin of `project`, by the
/// project's own source.
pub async fn is_admin(
    pool: &sqlx::PgPool,
    project: &ProjectId,
    (issuer, subject): (&str, &str),
) -> Result<bool, StoreError> {
    let mut transaction = in_project(pool, project).await?;
    Ok(sqlx::query_scalar(
        "SELECT CASE WHEN coalesce((SELECT team FROM project), false)
            THEN EXISTS (SELECT 1 FROM claimed_admin c
                         JOIN person p ON p.project_id = c.project_id AND p.id = c.person_id
                         WHERE p.issuer = $1 AND p.subject = $2)
            ELSE EXISTS (SELECT 1 FROM project_admin WHERE issuer = $1 AND subject = $2) END",
    )
    .bind(issuer)
    .bind(subject)
    .fetch_one(&mut *transaction)
    .await?)
}

/// How many project admins `project` has by its own source: a team project's claimed ones, any
/// other's invited ones, redeemed or not.
pub async fn admins(pool: &sqlx::PgPool, project: &ProjectId) -> Result<u32, StoreError> {
    let mut transaction = in_project(pool, project).await?;
    let count: i64 = sqlx::query_scalar(
        "SELECT CASE WHEN coalesce((SELECT team FROM project), false)
            THEN (SELECT count(*) FROM claimed_admin)
            ELSE (SELECT count(*) FROM invitation WHERE role = $1) END",
    )
    .bind(INVITED_ROLE)
    .fetch_one(&mut *transaction)
    .await?;
    u32::try_from(count).map_err(|_| unknown(&count.to_string()))
}

/// Keeps, as part of `work`, what the team issuer's role claim said of the person `issuer` vouched
/// for as `subject`: a project admin of a team project, with the claim's time, when it named the
/// project and the person exists; no longer one otherwise. An invitation project keeps nothing.
pub async fn keep_claim(
    work: &mut Work,
    (issuer, subject): (&str, &str),
    names: bool,
) -> Result<(), StoreError> {
    if !is_team(work.connection()).await? {
        return Ok(());
    }
    let statement = if names {
        "INSERT INTO claimed_admin (project_id, person_id)
         SELECT project_id, id FROM person WHERE issuer = $1 AND subject = $2
         ON CONFLICT (project_id, person_id) DO UPDATE SET claimed_at = now()"
    } else {
        "DELETE FROM claimed_admin c USING person p
         WHERE p.project_id = c.project_id AND p.id = c.person_id
           AND p.issuer = $1 AND p.subject = $2"
    };
    sqlx::query(statement)
        .bind(issuer)
        .bind(subject)
        .execute(work.connection())
        .await?;
    Ok(())
}
