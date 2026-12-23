//! Grants and approvals in conductor's PostgreSQL, each query confined to its project. A Grant
//! keeps the values it was approved with; a revoked one stays, marked revoked, as its revocation.

use serde_json::Value;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};

use crate::database::{Hold, StoreError, Work, in_project, projects_answered};
use crate::ids::{ApprovalId, GrantId, PersonId, ProjectId, RunId, StepId};

use super::super::domain::{
    Approval, ApprovalLifetime, ApprovalState, Approved, Effect, Endpoint, Grant, Method, ToolName,
    Use,
};
use super::super::ports::{GovernanceStore, Kept, UseOf};
use super::approval_rows::{ApprovalRow, approval_of};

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
    pub(super) pool: PgPool,
}

impl PgGovernance {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

pub(super) fn unknown(what: &str) -> StoreError {
    StoreError::Unknown(what.to_owned())
}

/// The endpoint a row names in its `connector`, `endpoint`, `method` and `path` columns, as both a
/// Grant and a run's step store it.
pub fn endpoint_of(row: &PgRow) -> Result<Endpoint, StoreError> {
    let method: String = row.try_get("method")?;
    Ok(Endpoint {
        connector: row.try_get("connector")?,
        name: row.try_get("endpoint")?,
        method: Method::parse(&method).ok_or_else(|| unknown(&method))?,
        path: row.try_get("path")?,
    })
}

/// The approval opened for each of `steps` that has one, read in the caller's transaction confined
/// to their project, as `(step, approval)`.
pub async fn approvals_of(
    connection: &mut PgConnection,
    steps: &[String],
) -> Result<Vec<(String, String)>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT step_id::text, id::text FROM approval WHERE step_id = ANY($1::uuid[])",
    )
    .bind(steps)
    .fetch_all(connection)
    .await?)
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
        endpoint: endpoint_of(row)?,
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

/// The query of one approval by its id, with every column an approval is read with, in the order
/// of `ApprovalRow`.
macro_rules! approval_columns {
    () => {
        "SELECT run_id::text, step_id::text, person_id::text, state, expires_at <= now(),
                answered_by::text, tree_version, node
         FROM approval WHERE id = $1::uuid"
    };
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
        work: &mut Work,
        project: &ProjectId,
        (run, step): (&RunId, &StepId),
        (person, lifetime, effect): (Option<&PersonId>, ApprovalLifetime, &Value),
    ) -> Result<ApprovalId, StoreError> {
        let id: String = sqlx::query_scalar(
            "INSERT INTO approval
                 (project_id, run_id, step_id, effect, state, person_id, expires_at)
             VALUES ($1::uuid, $2::uuid, $3::uuid, $4::jsonb, 'pending', $5::uuid,
                     now() + make_interval(secs => $6))
             RETURNING id::text",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .bind(step.as_str())
        .bind(effect.to_string())
        .bind(person.map(PersonId::as_str))
        .bind(f64::from(lifetime.seconds()))
        .fetch_one(work.connection())
        .await?;
        ApprovalId::parse(&id).map_err(|error| unknown(&error.0))
    }

    async fn approval(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
        hold: bool,
    ) -> Result<Option<Approval>, StoreError> {
        let query = if hold {
            concat!(approval_columns!(), " FOR UPDATE")
        } else {
            approval_columns!()
        };
        let row: Option<ApprovalRow> = sqlx::query_as(query)
            .bind(approval.as_str())
            .fetch_optional(work.connection())
            .await?;
        row.map(approval_of).transpose()
    }

    async fn mark(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
        (state, answered): (ApprovalState, Option<(&PersonId, u32, &str)>),
    ) -> Result<bool, StoreError> {
        let changed = sqlx::query(
            "UPDATE approval SET state = $2, answered_at = now(), answered_by = $3::uuid,
                 tree_version = $4, node = $5
             WHERE id = $1::uuid AND state = 'pending'",
        )
        .bind(approval.as_str())
        .bind(state.as_str())
        .bind(answered.map(|(person, _, _)| person.as_str()))
        .bind(answered.map(|(_, version, _)| i32::try_from(version).unwrap_or(i32::MAX)))
        .bind(answered.map(|(_, _, node)| node))
        .execute(work.connection())
        .await?
        .rows_affected();
        Ok(changed == 1)
    }

    async fn due(&self, work: &mut Work) -> Result<Vec<ApprovalId>, StoreError> {
        let due: Vec<String> = sqlx::query_scalar(
            "SELECT id::text FROM approval WHERE state = 'pending' AND expires_at <= now()
             ORDER BY expires_at",
        )
        .fetch_all(work.connection())
        .await?;
        due.iter()
            .map(|id| ApprovalId::parse(id).map_err(|error| unknown(&error.0)))
            .collect()
    }

    async fn cancel(&self, work: &mut Work, runs: &[RunId]) -> Result<(), StoreError> {
        let runs: Vec<&str> = runs.iter().map(RunId::as_str).collect();
        sqlx::query(
            "UPDATE approval SET state = 'cancelled', answered_at = now()
             WHERE run_id = ANY($1::uuid[]) AND state = 'pending'",
        )
        .bind(runs)
        .execute(work.connection())
        .await?;
        Ok(())
    }

    async fn projects_with_approvals(&self) -> Result<Vec<ProjectId>, StoreError> {
        projects_answered(
            &self.pool,
            "SELECT id::text FROM projects_with_approvals() AS id ORDER BY 1",
        )
        .await
    }
}
