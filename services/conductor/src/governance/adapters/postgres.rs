//! Grants and approvals in conductor's PostgreSQL, each query confined to its project.

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::database::{StoreError, in_project};
use crate::ids::{ApprovalId, ProjectId, RunId};

use super::super::domain::{ApprovalState, Effect, Endpoint, Grant, Method, ToolName};
use super::super::ports::GovernanceStore;

#[derive(Clone)]
pub struct PgGovernance {
    pool: PgPool,
}

impl PgGovernance {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn unknown(what: &str) -> StoreError {
    StoreError::Unknown(what.to_owned())
}

/// The endpoint a row names in its `connector`, `endpoint`, `method` and `path` columns, as both a
/// Grant and a run store it.
pub fn endpoint(row: &PgRow) -> Result<Endpoint, StoreError> {
    let method: String = row.try_get("method")?;
    Ok(Endpoint {
        connector: row.try_get("connector")?,
        name: row.try_get("endpoint")?,
        method: Method::parse(&method).ok_or_else(|| unknown(&method))?,
        path: row.try_get("path")?,
    })
}

fn grant(row: &PgRow) -> Result<Grant, StoreError> {
    let effect: String = row.try_get("effect")?;
    Ok(Grant {
        endpoint: endpoint(row)?,
        effect: Effect::parse(&effect).ok_or_else(|| unknown(&effect))?,
    })
}

impl GovernanceStore for PgGovernance {
    async fn grant(
        &self,
        project: &ProjectId,
        tool: &ToolName,
    ) -> Result<Option<Grant>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query(
            "SELECT connector, endpoint, method, path, effect FROM tool_grant
             WHERE project_id = $1::uuid AND tool = $2",
        )
        .bind(project.as_str())
        .bind(tool.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        row.as_ref().map(grant).transpose()
    }

    async fn open_approval(
        &self,
        project: &ProjectId,
        run: &RunId,
        effect: &Value,
    ) -> Result<ApprovalId, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let id: String = sqlx::query_scalar(
            "INSERT INTO approval (project_id, run_id, effect, state)
             VALUES ($1::uuid, $2::uuid, $3::jsonb, 'pending') RETURNING id::text",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .bind(effect.to_string())
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        ApprovalId::parse(&id).map_err(|error| unknown(&error.0))
    }

    async fn approval(
        &self,
        project: &ProjectId,
        approval: &ApprovalId,
    ) -> Result<Option<(RunId, ApprovalState)>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query(
            "SELECT run_id::text AS run_id, state FROM approval
             WHERE project_id = $1::uuid AND id = $2::uuid",
        )
        .bind(project.as_str())
        .bind(approval.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        let Some(row) = row else { return Ok(None) };
        let run: String = row.try_get("run_id")?;
        let state: String = row.try_get("state")?;
        Ok(Some((
            RunId::parse(&run).map_err(|error| unknown(&error.0))?,
            ApprovalState::parse(&state).ok_or_else(|| unknown(&state))?,
        )))
    }

    async fn mark_approved(
        &self,
        project: &ProjectId,
        approval: &ApprovalId,
    ) -> Result<bool, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let changed = sqlx::query(
            "UPDATE approval SET state = 'approved', answered_at = now()
             WHERE project_id = $1::uuid AND id = $2::uuid AND state = 'pending'",
        )
        .bind(project.as_str())
        .bind(approval.as_str())
        .execute(&mut *transaction)
        .await?
        .rows_affected();
        transaction.commit().await?;
        Ok(changed == 1)
    }
}
