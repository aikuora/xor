//! Grants and approvals in conductor's PostgreSQL, each query confined to its project. A Grant
//! keeps the values it was approved with; a revoked one stays, marked revoked, as its revocation.

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};

use crate::database::{Hold, StoreError, Work, in_project};
use crate::ids::{ApprovalId, GrantId, PersonId, ProjectId, RunId};

use super::super::domain::{
    ApprovalState, Approved, Effect, Endpoint, Grant, Method, ToolName, Use,
};
use super::super::ports::{GovernanceStore, Kept, UseOf};

/// Writes the Grant of one use as a project admin approved it, in place of the one not revoked.
const APPROVE: &str = "INSERT INTO tool_grant
        (project_id, tool, connector, endpoint, method, path, effect, version_id, manifest_hash,
         host, credential, facts, approved_by, approved_at)
    VALUES ($1::uuid, $2, $3, $4, $5, $6, $7, $8::uuid, decode($9, 'hex'), $10, $11, $12::jsonb,
            $13::uuid, now())
    ON CONFLICT (project_id, tool, connector, endpoint) WHERE revoked_at IS NULL DO UPDATE
    SET method = excluded.method, path = excluded.path, effect = excluded.effect,
        version_id = excluded.version_id, manifest_hash = excluded.manifest_hash,
        host = excluded.host, credential = excluded.credential, facts = excluded.facts,
        approved_by = excluded.approved_by, approved_at = excluded.approved_at";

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

/// The Grants `condition` selects, with the columns a Grant is read with.
macro_rules! grants {
    ($condition:literal) => {
        concat!(
            "SELECT id::text AS id, tool, connector, endpoint, method, path, effect, host,
                    credential, facts::text AS facts FROM tool_grant ",
            $condition
        )
    };
}

fn kept(row: &PgRow) -> Result<Kept, StoreError> {
    let id: String = row.try_get("id")?;
    let tool: String = row.try_get("tool")?;
    let effect: String = row.try_get("effect")?;
    let tool = ToolName::parse(&tool).ok_or_else(|| unknown(&tool))?;
    let grant = Grant {
        endpoint: endpoint(row)?,
        effect: Effect::parse(&effect).ok_or_else(|| unknown(&effect))?,
    };
    let values = values(row, &tool, &grant)?;
    Ok(Kept {
        id: GrantId::parse(&id).map_err(|error| unknown(&error.0))?,
        tool,
        grant,
        values,
    })
}

/// The values a Grant was approved with; `None` for a Grant kept without values.
fn values(row: &PgRow, tool: &ToolName, grant: &Grant) -> Result<Option<Use>, StoreError> {
    let Some(host) = row.try_get::<Option<String>, _>("host")? else {
        return Ok(None);
    };
    let credential: Option<String> = row.try_get("credential")?;
    let facts: Option<String> = row.try_get("facts")?;
    Ok(Some(Use {
        tool: tool.clone(),
        endpoint: grant.endpoint.clone(),
        effect: grant.effect,
        host,
        credential: credential.unwrap_or_default(),
        facts: serde_json::from_str(facts.as_deref().unwrap_or("{}"))
            .map_err(|error| unknown(&error.to_string()))?,
    }))
}

impl PgGovernance {
    /// The Grants `text` selects, with `bound` as its parameters in order.
    async fn select(
        &self,
        project: &ProjectId,
        text: &'static str,
        bound: &[&str],
    ) -> Result<Vec<Kept>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let kept = select(&mut transaction, text, bound).await?;
        transaction.commit().await?;
        Ok(kept)
    }
}

/// The Grants `text` selects on `connection`, with `bound` as its parameters in order.
async fn select(
    connection: &mut PgConnection,
    text: &'static str,
    bound: &[&str],
) -> Result<Vec<Kept>, StoreError> {
    let mut query = sqlx::query(text);
    for value in bound {
        query = query.bind(*value);
    }
    let rows = query.fetch_all(connection).await?;
    rows.iter().map(kept).collect()
}

impl GovernanceStore for PgGovernance {
    async fn begin(&self, project: &ProjectId) -> Result<Work, StoreError> {
        Work::begin(&self.pool, project).await
    }

    async fn grants(&self, project: &ProjectId, tool: &ToolName) -> Result<Vec<Kept>, StoreError> {
        self.select(
            project,
            grants!("WHERE tool = $1 AND revoked_at IS NULL ORDER BY connector, endpoint"),
            &[tool.as_str()],
        )
        .await
    }

    async fn grant_of(
        &self,
        work: &mut Work,
        use_of: UseOf<'_>,
    ) -> Result<(Option<Kept>, Option<GrantId>), StoreError> {
        let bound = [use_of.tool.as_str(), use_of.connector, use_of.endpoint];
        let live = select(
            work.connection(),
            grants!("WHERE tool = $1 AND connector = $2 AND endpoint = $3 AND revoked_at IS NULL"),
            &bound,
        )
        .await?
        .pop();
        let revoked = select(
            work.connection(),
            grants!(
                "WHERE tool = $1 AND connector = $2 AND endpoint = $3 AND revoked_at IS NOT NULL
                 ORDER BY revoked_at DESC LIMIT 1"
            ),
            &bound,
        )
        .await?
        .pop()
        .map(|kept| kept.id);
        Ok((live, revoked))
    }

    async fn writes(&self, work: &mut Work, tool: &ToolName) -> Result<Vec<Endpoint>, StoreError> {
        let kept = select(
            work.connection(),
            grants!("WHERE tool = $1 AND effect = 'write'"),
            &[tool.as_str()],
        )
        .await?;
        Ok(kept.into_iter().map(|kept| kept.grant.endpoint).collect())
    }

    async fn live(&self, project: &ProjectId) -> Result<Vec<Kept>, StoreError> {
        self.select(
            project,
            grants!(
                "WHERE revoked_at IS NULL ORDER BY approved_at NULLS FIRST, tool, connector, endpoint"
            ),
            &[],
        )
        .await
    }

    async fn approve(
        &self,
        work: &mut Work,
        (project, person): (&ProjectId, &PersonId),
        approved: &Approved,
        uses: &[Use],
    ) -> Result<(), StoreError> {
        for each in uses {
            let facts =
                serde_json::to_string(&each.facts).map_err(|error| unknown(&error.to_string()))?;
            sqlx::query(APPROVE)
                .bind(project.as_str())
                .bind(each.tool.as_str())
                .bind(&each.endpoint.connector)
                .bind(&each.endpoint.name)
                .bind(each.endpoint.method.as_str())
                .bind(&each.endpoint.path)
                .bind(each.effect.as_str())
                .bind(approved.version.as_str())
                .bind(&approved.hash)
                .bind(&each.host)
                .bind(&each.credential)
                .bind(facts)
                .bind(person.as_str())
                .execute(work.connection())
                .await?;
        }
        Ok(())
    }

    async fn revoke(
        &self,
        work: &mut Work,
        project: &ProjectId,
        grant: &GrantId,
        person: &PersonId,
    ) -> Result<Option<Kept>, StoreError> {
        let connector: Option<String> = sqlx::query_scalar(
            "SELECT connector FROM tool_grant WHERE id = $1::uuid AND revoked_at IS NULL",
        )
        .bind(grant.as_str())
        .fetch_optional(work.connection())
        .await?;
        let Some(connector) = connector else {
            return Ok(None);
        };
        // Held before the Grant is marked: a call being recorded through the connector commits
        // first and is counted, or reads the Grant revoked.
        work.hold(project, &connector, Hold::Alone).await?;
        let row = sqlx::query(
            "UPDATE tool_grant SET revoked_at = now(), revoked_by = $2::uuid
             WHERE id = $1::uuid AND revoked_at IS NULL
             RETURNING id::text AS id, tool, connector, endpoint, method, path, effect, host,
                       credential, facts::text AS facts",
        )
        .bind(grant.as_str())
        .bind(person.as_str())
        .fetch_optional(work.connection())
        .await?;
        row.as_ref().map(kept).transpose()
    }

    async fn revoked(
        &self,
        project: &ProjectId,
        grant: &GrantId,
    ) -> Result<Option<Kept>, StoreError> {
        Ok(self
            .select(
                project,
                grants!("WHERE id = $1::uuid AND revoked_at IS NOT NULL"),
                &[grant.as_str()],
            )
            .await?
            .pop())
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

    async fn approval_of_run(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<ApprovalId>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let id: Option<String> = sqlx::query_scalar(
            "SELECT id::text FROM approval WHERE project_id = $1::uuid AND run_id = $2::uuid",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        id.map(|id| ApprovalId::parse(&id).map_err(|error| unknown(&error.0)))
            .transpose()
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
