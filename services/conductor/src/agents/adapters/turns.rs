//! What the record and runs ask of sessions, as part of their own work: the record reads the model
//! step a turn asks, holding the session's row, and queues the turn once its model call has an
//! outcome; runs tell the session a run of its ended, which queues a turn waiting for it.

use crate::database::{StoreError, Work};
use crate::ids::{AgentSessionId, ProjectId};
use crate::record::{Pending as RecordPending, SessionStep, Turns};
use crate::runs::{Pending as RunsPending, Sessions};

use super::postgres::queued;

/// Sessions' turns, written only through the work the record or runs hand over.
pub struct SessionTurns;

async fn current(
    work: &mut Work,
    session: &AgentSessionId,
) -> Result<Option<(SessionStep, String)>, StoreError> {
    let row: Option<(Option<String>, String)> = sqlx::query_as(
        "SELECT model_step, agent FROM session
         WHERE id = $1::uuid AND state = 'working' FOR UPDATE",
    )
    .bind(session.as_str())
    .fetch_optional(work.connection())
    .await?;
    Ok(row.and_then(|(step, agent)| {
        step.as_deref()
            .and_then(SessionStep::model)
            .map(|step| (step, agent))
    }))
}

/// A turn not held, let go until its model call's outcome came, queued again at once. Its row is
/// locked even while it is held, so a holder letting it go to wait for this outcome does so only
/// after this commits, and then reads the outcome; one that let it go first is queued here.
async fn requeue(work: &mut Work, session: &AgentSessionId) -> Result<(), StoreError> {
    let held: Option<bool> = sqlx::query_scalar(
        "SELECT held FROM session WHERE id = $1::uuid AND state = 'working' FOR UPDATE",
    )
    .bind(session.as_str())
    .fetch_optional(work.connection())
    .await?;
    if held == Some(false) {
        sqlx::query("UPDATE session SET lease_until = '-infinity' WHERE id = $1::uuid")
            .bind(session.as_str())
            .execute(work.connection())
            .await?;
        queued(work.connection()).await?;
    }
    Ok(())
}

/// Notes the step whose run ended; a turn waiting for it is queued again, the time it waited
/// left out of its time.
async fn run_ended(
    work: &mut Work,
    session: &AgentSessionId,
    step: &str,
) -> Result<(), StoreError> {
    let state: Option<String> =
        sqlx::query_scalar("SELECT state FROM session WHERE id = $1::uuid FOR UPDATE")
            .bind(session.as_str())
            .fetch_optional(work.connection())
            .await?;
    match state.as_deref() {
        Some("working") => {
            sqlx::query("UPDATE session SET run_ended = $2 WHERE id = $1::uuid")
                .bind(session.as_str())
                .bind(step)
                .execute(work.connection())
                .await?;
        }
        Some("waiting") => {
            sqlx::query(
                "UPDATE session SET run_ended = $2, state = 'working', lease_until = '-infinity',
                     waited = waited + (now() - released_at)
                 WHERE id = $1::uuid",
            )
            .bind(session.as_str())
            .bind(step)
            .execute(work.connection())
            .await?;
            queued(work.connection()).await?;
        }
        _ => {}
    }
    Ok(())
}

impl Turns for SessionTurns {
    fn current_model_step<'a>(
        &'a self,
        work: &'a mut Work,
        _project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> RecordPending<'a, Option<(SessionStep, String)>> {
        Box::pin(current(work, session))
    }

    fn requeue<'a>(
        &'a self,
        work: &'a mut Work,
        _project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> RecordPending<'a, ()> {
        Box::pin(requeue(work, session))
    }
}

impl Sessions for SessionTurns {
    fn run_ended<'a>(
        &'a self,
        work: &'a mut Work,
        _project: &'a ProjectId,
        (session, step): (&'a AgentSessionId, &'a str),
    ) -> RunsPending<'a, ()> {
        Box::pin(run_ended(work, session, step))
    }
}
