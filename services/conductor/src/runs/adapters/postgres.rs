//! Runs in conductor's PostgreSQL, each query confined to its project.

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::database::{StoreError, Work, in_project};
use crate::governance::ToolName;
use crate::ids::{AgentSessionId, ProjectId, RunId};

use super::super::domain::{Ended, RunCall, RunState, SessionRun, ToolCallView, Work as RunWork};
use super::super::ports::{Finish, NewRun, RunStore};

#[derive(Clone)]
pub struct PgRuns {
    pool: PgPool,
}

impl PgRuns {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn unknown(what: &str) -> StoreError {
    StoreError::Unknown(what.chars().take(64).collect())
}

fn run_id(text: &str) -> Result<RunId, StoreError> {
    RunId::parse(text).map_err(|error| unknown(&error.0))
}

fn tool(row: &PgRow) -> Result<ToolName, StoreError> {
    let tool: String = row.try_get("tool")?;
    ToolName::parse(&tool).ok_or_else(|| unknown(&tool))
}

impl PgRuns {
    /// The row of `run`, with every column a run is read with, if it exists.
    async fn row(&self, project: &ProjectId, run: &RunId) -> Result<Option<PgRow>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query(
            "SELECT tool, state, output FROM run WHERE project_id = $1::uuid AND id = $2::uuid",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(row)
    }
}

impl PgRuns {
    /// The runs steps of `session` started, oldest first; only that of `step`, when one is named.
    async fn session_runs(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
        step: Option<&str>,
    ) -> Result<Vec<SessionRun>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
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

fn state(row: &PgRow) -> Result<RunState, StoreError> {
    let state: String = row.try_get("state")?;
    RunState::parse(&state).ok_or_else(|| unknown(&state))
}

fn work(row: &PgRow) -> Result<RunWork, StoreError> {
    let run: String = row.try_get("id")?;
    let input: String = row.try_get("input")?;
    Ok(RunWork {
        run: run_id(&run)?,
        tool: tool(row)?,
        input: serde_json::from_str::<Value>(&input)
            .map_err(|error| unknown(&error.to_string()))?,
    })
}

/// A run that just ended, as `RETURNING id::text, session_id::text, session_step` gives it.
fn ended(
    (run, session, step): (String, Option<String>, Option<String>),
) -> Result<Ended, StoreError> {
    let session = match (session, step) {
        (Some(session), Some(step)) => Some((
            AgentSessionId::parse(&session).map_err(|error| unknown(&error.0))?,
            step,
        )),
        _ => None,
    };
    Ok(Ended {
        run: run_id(&run)?,
        session,
    })
}

impl RunStore for PgRuns {
    async fn begin(&self, project: &ProjectId) -> Result<Work, StoreError> {
        Work::begin(&self.pool, project).await
    }

    async fn create(&self, project: &ProjectId, run: NewRun<'_>) -> Result<RunId, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let (session, step) = run.session.unzip();
        let id: String = sqlx::query_scalar(
            "INSERT INTO run (project_id, tool, input, state, session_id, session_step)
             VALUES ($1::uuid, $2, $3::jsonb, $4, $5::uuid, $6) RETURNING id::text",
        )
        .bind(project.as_str())
        .bind(run.tool.as_str())
        .bind(run.input.to_string())
        .bind(run.state.as_str())
        .bind(session.map(AgentSessionId::as_str))
        .bind(step)
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        run_id(&id)
    }

    async fn transition(
        &self,
        project: &ProjectId,
        run: &RunId,
        from: RunState,
        to: RunState,
    ) -> Result<bool, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let changed = sqlx::query(
            "UPDATE run SET state = $3 WHERE project_id = $1::uuid AND id = $2::uuid AND state = $4",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .bind(to.as_str())
        .bind(from.as_str())
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        transaction.commit().await?;
        Ok(changed == 1)
    }

    async fn claim(&self, project: &ProjectId) -> Result<Option<RunWork>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query(
            "UPDATE run SET state = 'running'
             WHERE (project_id, id) = (
                 SELECT project_id, id FROM run
                 WHERE project_id = $1::uuid AND state = 'queued'
                 ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED)
             RETURNING id::text AS id, tool, input::text AS input",
        )
        .bind(project.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        row.as_ref().map(work).transpose()
    }

    async fn finish(
        &self,
        work: &mut Work,
        (project, run): (&ProjectId, &RunId),
        finish: Finish<'_>,
    ) -> Result<Option<Ended>, StoreError> {
        let startup = i64::try_from(finish.startup_micros).unwrap_or(i64::MAX);
        let row: Option<(String, Option<String>, Option<String>)> = sqlx::query_as(
            "UPDATE run SET state = $3, output = $4, startup_micros = $5
             WHERE project_id = $1::uuid AND id = $2::uuid AND state = 'running'
             RETURNING id::text, session_id::text, session_step",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .bind(finish.outcome.state().as_str())
        .bind(finish.output)
        .bind(startup)
        .fetch_optional(work.connection())
        .await?;
        row.map(ended).transpose()
    }

    async fn read(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<ToolCallView>, StoreError> {
        let Some(row) = self.row(project, run).await? else {
            return Ok(None);
        };
        Ok(Some(ToolCallView {
            tool: row.try_get("tool")?,
            state: state(&row)?,
            output: row.try_get("output")?,
        }))
    }

    async fn of_session_step(
        &self,
        project: &ProjectId,
        (session, step): (&AgentSessionId, &str),
    ) -> Result<Option<SessionRun>, StoreError> {
        let runs = self.session_runs(project, session, Some(step)).await?;
        Ok(runs.into_iter().next())
    }

    async fn of_session(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> Result<Vec<SessionRun>, StoreError> {
        self.session_runs(project, session, None).await
    }

    async fn running_tool(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<ToolName>, StoreError> {
        let Some(row) = self.row(project, run).await? else {
            return Ok(None);
        };
        if state(&row)? == RunState::Running {
            tool(&row).map(Some)
        } else {
            Ok(None)
        }
    }

    async fn call_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<RunCall>, StoreError> {
        let Some(row) = self.row(project, run).await? else {
            return Ok(None);
        };
        Ok(Some(RunCall {
            tool: tool(&row)?,
            ended: state(&row)?.ended(),
        }))
    }

    async fn fail_unstarted(
        &self,
        work: &mut Work,
        (project, tools): (&ProjectId, &[ToolName]),
        reason: &str,
    ) -> Result<Vec<Ended>, StoreError> {
        let tools: Vec<&str> = tools.iter().map(ToolName::as_str).collect();
        let rows: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
            "UPDATE run SET state = 'failed', output = $2
             WHERE project_id = $1::uuid AND state IN ('waiting', 'queued') AND tool = ANY($3)
             RETURNING id::text, session_id::text, session_step",
        )
        .bind(project.as_str())
        .bind(reason)
        .bind(tools)
        .fetch_all(work.connection())
        .await?;
        rows.into_iter().map(ended).collect()
    }
}
