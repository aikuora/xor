//! Runs in conductor's PostgreSQL, each query confined to its project.

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::database::{StoreError, in_project};
use crate::governance::{Endpoint, Scope, ToolName, endpoint_of_row as endpoint};
use crate::ids::{ProjectId, RunId};

use super::super::domain::{RunCall, RunState, ToolCallView, Work};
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

/// A run's call, whether it ended, and whether it is running.
struct CallState {
    call: RunCall,
    running: bool,
}

impl PgRuns {
    /// The row of `run`, with every column a run is read with, if it exists.
    async fn row(&self, project: &ProjectId, run: &RunId) -> Result<Option<PgRow>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query(
            "SELECT tool, state, output, connector, endpoint, method, path FROM run
             WHERE project_id = $1::uuid AND id = $2::uuid",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(row)
    }

    async fn state_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<CallState>, StoreError> {
        let Some(row) = self.row(project, run).await? else {
            return Ok(None);
        };
        let tool: String = row.try_get("tool")?;
        let state = state(&row)?;
        Ok(Some(CallState {
            call: RunCall {
                tool: ToolName::parse(&tool).ok_or_else(|| unknown(&tool))?,
                endpoint: endpoint(&row)?,
                ended: state.ended(),
            },
            running: state == RunState::Running,
        }))
    }
}

fn state(row: &PgRow) -> Result<RunState, StoreError> {
    let state: String = row.try_get("state")?;
    RunState::parse(&state).ok_or_else(|| unknown(&state))
}

fn work(row: &PgRow) -> Result<Work, StoreError> {
    let run: String = row.try_get("id")?;
    let tool: String = row.try_get("tool")?;
    let input: String = row.try_get("input")?;
    Ok(Work {
        run: RunId::parse(&run).map_err(|error| unknown(&error.0))?,
        tool: ToolName::parse(&tool).ok_or_else(|| unknown(&tool))?,
        input: serde_json::from_str::<Value>(&input)
            .map_err(|error| unknown(&error.to_string()))?,
        endpoint: endpoint(row)?,
    })
}

impl RunStore for PgRuns {
    async fn create(&self, project: &ProjectId, run: NewRun<'_>) -> Result<RunId, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let id: String = sqlx::query_scalar(
            "INSERT INTO run (project_id, tool, input, connector, endpoint, method, path, state)
             VALUES ($1::uuid, $2, $3::jsonb, $4, $5, $6, $7, $8) RETURNING id::text",
        )
        .bind(project.as_str())
        .bind(run.tool.as_str())
        .bind(run.input.to_string())
        .bind(&run.endpoint.connector)
        .bind(&run.endpoint.name)
        .bind(run.endpoint.method.as_str())
        .bind(&run.endpoint.path)
        .bind(run.state.as_str())
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        RunId::parse(&id).map_err(|error| unknown(&error.0))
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

    async fn claim(&self, project: &ProjectId) -> Result<Option<Work>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query(
            "UPDATE run SET state = 'running'
             WHERE (project_id, id) = (
                 SELECT project_id, id FROM run
                 WHERE project_id = $1::uuid AND state = 'queued'
                 ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED)
             RETURNING id::text AS id, tool, input::text AS input, connector, endpoint, method, path",
        )
        .bind(project.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        row.as_ref().map(work).transpose()
    }

    async fn finish(
        &self,
        project: &ProjectId,
        run: &RunId,
        finish: Finish<'_>,
    ) -> Result<bool, StoreError> {
        let startup = i64::try_from(finish.startup_micros).unwrap_or(i64::MAX);
        let mut transaction = in_project(&self.pool, project).await?;
        let changed = sqlx::query(
            "UPDATE run SET state = $3, output = $4, startup_micros = $5
             WHERE project_id = $1::uuid AND id = $2::uuid AND state = 'running'",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .bind(finish.outcome.state().as_str())
        .bind(finish.output)
        .bind(startup)
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        transaction.commit().await?;
        Ok(changed == 1)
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

    async fn running_endpoint(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<(ToolName, Endpoint)>, StoreError> {
        Ok(self
            .state_of(project, run)
            .await?
            .filter(|state| state.running)
            .map(|state| (state.call.tool, state.call.endpoint)))
    }

    async fn call_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<RunCall>, StoreError> {
        Ok(self.state_of(project, run).await?.map(|call| call.call))
    }

    async fn fail_unstarted(
        &self,
        project: &ProjectId,
        scope: &Scope,
        reason: &str,
    ) -> Result<Vec<RunId>, StoreError> {
        let (tool, name) = scope
            .use_of
            .as_ref()
            .map_or_default(|(tool, name)| (Some(tool.as_str()), Some(name.as_str())));
        let mut transaction = in_project(&self.pool, project).await?;
        let ids: Vec<String> = sqlx::query_scalar(
            "UPDATE run SET state = 'failed', output = $3
             WHERE project_id = $1::uuid AND state IN ('waiting', 'queued') AND connector = $2
               AND ($4::text IS NULL OR tool = $4) AND ($5::text IS NULL OR endpoint = $5)
             RETURNING id::text",
        )
        .bind(project.as_str())
        .bind(&scope.connector)
        .bind(reason)
        .bind(tool)
        .bind(name)
        .fetch_all(&mut *transaction)
        .await?;
        transaction.commit().await?;
        ids.iter()
            .map(|id| RunId::parse(id).map_err(|error| unknown(&error.0)))
            .collect()
    }
}
