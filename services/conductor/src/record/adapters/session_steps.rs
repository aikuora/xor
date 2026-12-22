//! A session's model steps in conductor's PostgreSQL: each model call or refusal of the session,
//! with its outcome and that outcome's content.

use protocol::{ModelProvider, ProviderKind};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::database::{StoreError, in_project, unknown};
use crate::ids::{AgentSessionId, ProjectId};

use super::super::domain::{KeptOutcome, KeptStep};
use super::super::ports::SessionSteps;
use super::postgres::PgRecord;

/// Each model call and refusal of a session, joined to its outcome and that outcome's content.
const STEPS: &str = "
    SELECT c.session_step, c.kind, c.agent, c.provider, c.provider_kind, c.model,
           to_char(c.recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at,
           c.recorded_at < clock_timestamp() - make_interval(secs => $3) AS old,
           o.id AS outcome_entry, COALESCE(o.finish, '') AS finish, b.body,
           CASE WHEN c.kind = 'model_call.refused' THEN 'refused' ELSE o.kind END AS outcome_kind,
           COALESCE(o.outcome, c.outcome, '') AS code,
           (extract(epoch FROM o.recorded_at - c.recorded_at) * 1000)::bigint AS took
    FROM record_entry c
    LEFT JOIN record_entry o
           ON c.kind = 'model_call' AND o.session_id = c.session_id
          AND o.session_step = c.session_step
          AND o.kind IN ('model_call.answered', 'model_call.failed', 'model_call.uncertain')
    LEFT JOIN record_content b ON b.id = o.content_id
    WHERE c.session_id = $1::uuid AND c.kind IN ('model_call', 'model_call.refused')
      AND starts_with(c.session_step, $2)
    ORDER BY c.id";

/// How the step stands; a refusal's reason and a failure's code are both its `code`.
fn outcome(row: &PgRow) -> Result<KeptOutcome, StoreError> {
    let outcome: Option<String> = row.try_get("outcome_kind")?;
    Ok(match outcome.as_deref() {
        None => KeptOutcome::Open,
        Some("refused") => KeptOutcome::Refused {
            reason: row.try_get("code")?,
        },
        Some("model_call.answered") => KeptOutcome::Answered {
            content: row.try_get("body")?,
            finish: row.try_get("finish")?,
        },
        Some("model_call.failed") => KeptOutcome::Failed {
            code: row.try_get("code")?,
        },
        Some(_) => KeptOutcome::Uncertain,
    })
}

fn provider(row: &PgRow) -> Result<ModelProvider, StoreError> {
    let kind: String = row.try_get("provider_kind")?;
    Ok(ModelProvider {
        name: row.try_get("provider")?,
        kind: ProviderKind::parse(&kind).ok_or_else(|| unknown(&kind))?,
    })
}

fn step(row: &PgRow) -> Result<KeptStep, StoreError> {
    Ok(KeptStep {
        step: row.try_get("session_step")?,
        agent: row.try_get("agent")?,
        provider: provider(row)?,
        model: row.try_get("model")?,
        recorded_at: row.try_get("at")?,
        old: row.try_get("old")?,
        outcome: outcome(row)?,
        took_ms: row.try_get("took")?,
        outcome_entry: row.try_get("outcome_entry")?,
    })
}

impl SessionSteps for PgRecord {
    async fn session_steps(
        &self,
        project: &ProjectId,
        (session, prefix): (&AgentSessionId, &str),
        seconds: u32,
    ) -> Result<Vec<KeptStep>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let rows = sqlx::query(STEPS)
            .bind(session.as_str())
            .bind(prefix)
            .bind(f64::from(seconds))
            .fetch_all(&mut *transaction)
            .await?;
        transaction.commit().await?;
        rows.iter().map(step).collect()
    }
}
