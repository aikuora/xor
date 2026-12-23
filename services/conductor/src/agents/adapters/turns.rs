//! What the record and runs ask of sessions, as part of their own work: the record reads the model
//! step a turn asks, holding the session's row, and the person the session belongs to, holds the
//! row before it records a model call's outcome, and queues the turn once that call has it; runs
//! tell the session that a call of a run of its waits for an approval, which its client is shown,
//! and that the run ended, which queues a turn waiting for it.

use crate::database::{StoreError, Work, unknown};
use crate::ids::{AgentSessionId, ApprovalId, PersonId, ProjectId};
use crate::record::{Pending as RecordPending, SessionStep, Turns};
use crate::runs::{Pending as RunsPending, Sessions};
use crate::trees::InterfaceTree;

use super::super::domain::{Event, ToolStep, origin};
use super::postgres::{insert_event, queued};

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

/// The person who started `session`, if one did.
async fn person(work: &mut Work, session: &AgentSessionId) -> Result<Option<PersonId>, StoreError> {
    let person: Option<Option<String>> =
        sqlx::query_scalar("SELECT person_id::text FROM session WHERE id = $1::uuid")
            .bind(session.as_str())
            .fetch_optional(work.connection())
            .await?;
    person
        .flatten()
        .map(|person| PersonId::parse(&person).map_err(|error| unknown(&error.0)))
        .transpose()
}

/// Holds `session`'s row, whatever its state, until the work ends.
async fn hold(work: &mut Work, session: &AgentSessionId) -> Result<(), StoreError> {
    sqlx::query("SELECT 1 FROM session WHERE id = $1::uuid FOR UPDATE")
        .bind(session.as_str())
        .execute(work.connection())
        .await?;
    Ok(())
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

/// Keeps, as the session's next event, that the call of `sequence` of the run the tool step `step`
/// started waits for `approval`, shown in `tree`, holding the session's row; each such call is saved once, so each
/// event is kept once, and its origin names the call.
async fn run_waits(
    work: &mut Work,
    (project, session): (&ProjectId, &AgentSessionId),
    step: &str,
    (sequence, approval, tree): (u32, &ApprovalId, &InterfaceTree),
) -> Result<(), StoreError> {
    let Some(tool) = ToolStep::parse(step) else {
        return Ok(());
    };
    let last: Option<i64> =
        sqlx::query_scalar("SELECT last_seq FROM session WHERE id = $1::uuid FOR UPDATE")
            .bind(session.as_str())
            .fetch_optional(work.connection())
            .await?;
    let Some(last) = last else {
        return Ok(());
    };
    let event = Event::ToolWaiting {
        tool_call_id: step.to_owned(),
        approval_id: approval.to_string(),
        tree: tree.clone(),
    };
    let origin = format!("{}/{sequence}", origin(&tool, event.kind()));
    let turn = i32::try_from(tool.turn).map_err(|_| unknown(step))?;
    let kept = (turn, origin.as_str());
    insert_event(
        work.connection(),
        (project, session),
        kept,
        (last + 1, &event),
    )
    .await?;
    sqlx::query("UPDATE session SET last_seq = $2 WHERE id = $1::uuid")
        .bind(session.as_str())
        .bind(last + 1)
        .execute(work.connection())
        .await?;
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

    fn person<'a>(
        &'a self,
        work: &'a mut Work,
        _project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> RecordPending<'a, Option<PersonId>> {
        Box::pin(person(work, session))
    }

    fn hold<'a>(
        &'a self,
        work: &'a mut Work,
        _project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> RecordPending<'a, ()> {
        Box::pin(hold(work, session))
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

    fn run_waits<'a>(
        &'a self,
        work: &'a mut Work,
        project: &'a ProjectId,
        (session, step): (&'a AgentSessionId, &'a str),
        waits: (u32, &'a ApprovalId, &'a InterfaceTree),
    ) -> RunsPending<'a, ()> {
        Box::pin(run_waits(work, (project, session), step, waits))
    }
}
