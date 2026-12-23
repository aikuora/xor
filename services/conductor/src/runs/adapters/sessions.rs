//! The runs a session's steps started, in conductor's PostgreSQL.

use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::database::{StoreError, in_project};
use crate::ids::{AgentSessionId, ProjectId};

use super::super::domain::SessionRun;
use super::postgres::{run_id, state};

/// The runs steps of `session` started, oldest first; only that of `step`, when one is named.
pub async fn runs_of(
    pool: &PgPool,
    project: &ProjectId,
    (session, step): (&AgentSessionId, Option<&str>),
) -> Result<Vec<SessionRun>, StoreError> {
    let mut transaction = in_project(pool, project).await?;
    let rows = sqlx::query(
        "SELECT id::text AS id, session_step, tool, state, output,
                to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at
         FROM run WHERE project_id = $1::uuid AND session_id = $2::uuid
           AND ($3::text IS NULL OR session_step = $3)
         ORDER BY created_at, id",
    )
    .bind(project.as_str())
    .bind(session.as_str())
    .bind(step)
    .fetch_all(&mut *transaction)
    .await?;
    transaction.commit().await?;
    rows.iter().map(session_run).collect()
}

fn session_run(row: &PgRow) -> Result<SessionRun, StoreError> {
    let run: String = row.try_get("id")?;
    Ok(SessionRun {
        run: run_id(&run)?,
        step: row.try_get("session_step")?,
        tool: row.try_get("tool")?,
        state: state(row)?,
        output: row.try_get("output")?,
        created_at: row.try_get("at")?,
    })
}
