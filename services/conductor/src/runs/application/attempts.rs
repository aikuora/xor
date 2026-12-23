//! How a run's attempt ends, recorded with its compute, and the answer that lets its waiting step
//! leave or ends the run. A run is queued again, or ends as rejected or expired, by whichever comes
//! second of its step's answer and its attempt's report that it waits; each holds the run's row, so
//! the run is queued once and handed out once, or ends once.

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId, RunId, StepId};

use super::super::domain::{Outcome, RunState, StepState};
use super::super::ports::{Finish, RunRecorder, RunStore, Sessions};
use super::tell;

#[derive(Debug, thiserror::Error)]
pub enum FinishError {
    #[error("the run is not running")]
    NotRunning,
    #[error("the run has no call that waits for its approval")]
    NoWait,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Stores how a running run's attempt ended, and records it with its compute, in one
/// transaction. An attempt that waits leaves the run waiting for its step's approval, queues it
/// again when that approval came first, or ends it when the step was rejected or its approval
/// expired first. Any other end ends the run. The session that started an ended run is told in the
/// same transaction. Only a running run's attempt ends, so a report of an attempt that already
/// ended is refused and records nothing.
pub async fn finish_run(
    (store, sessions): (&impl RunStore, &dyn Sessions),
    recorder: &impl RunRecorder,
    project: &ProjectId,
    run: &RunId,
    finish: Finish<'_>,
) -> Result<(), FinishError> {
    let (outcome, run_micros): (Outcome, u64) = (finish.outcome, finish.run_micros);
    if outcome == Outcome::Waiting {
        return wait((store, sessions, recorder), project, run, run_micros).await;
    }
    let mut work = store.begin(project).await?;
    let ended = store
        .finish(&mut work, (project, run), finish)
        .await?
        .ok_or(FinishError::NotRunning)?;
    tell(sessions, &mut work, project, &ended).await?;
    let attempt = (run, ended.person.as_ref());
    recorder
        .record_attempt(&mut work, project, attempt, (outcome.state(), run_micros))
        .await?;
    work.commit().await?;
    Ok(())
}

/// Ends a running run's attempt at the step it waits on, and records the attempt with its compute:
/// the run waits while the step does, is queued again once the step was approved, and ends,
/// telling its session, once the step was rejected or its approval expired.
async fn wait(
    (store, sessions, recorder): (&impl RunStore, &dyn Sessions, &impl RunRecorder),
    project: &ProjectId,
    run: &RunId,
    run_micros: u64,
) -> Result<(), FinishError> {
    let mut work = store.begin(project).await?;
    let ports = (store, sessions, recorder);
    match waited(ports, &mut work, (project, run), run_micros).await {
        Ok(()) => Ok(work.commit().await?),
        // The refusal held the run's row, which a hand-out right after it would skip as taken.
        Err(refused) => {
            work.abandon().await?;
            Err(refused)
        }
    }
}

/// `wait`'s part of `work`, which holds the run's row from its start.
async fn waited(
    (store, sessions, recorder): (&impl RunStore, &dyn Sessions, &impl RunRecorder),
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    run_micros: u64,
) -> Result<(), FinishError> {
    let Some((RunState::Running, person)) = store.hold(work, run).await? else {
        return Err(FinishError::NotRunning);
    };
    let step = store
        .waited_on(work, run)
        .await?
        .ok_or(FinishError::NoWait)?;
    let to = (step.state.run_after_wait(), run_micros);
    let ended = go_on((store, sessions), work, (project, run), to).await?;
    // An attempt that ended at its wait is recorded waiting, however the run goes on, unless the
    // step's answer ended the run.
    let state = ended.unwrap_or(RunState::Waiting);
    let attempt = (run, person.as_ref());
    recorder
        .record_attempt(work, project, attempt, (state, run_micros))
        .await?;
    Ok(())
}

/// Moves, as part of `work`, the running `run` to `to`, ending it, with its session told, when its
/// step's answer ended it: the state it ended in, if it did.
async fn go_on(
    (store, sessions): (&impl RunStore, &dyn Sessions),
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    (to, run_micros): (RunState, u64),
) -> Result<Option<RunState>, FinishError> {
    let moved = (RunState::Running, to);
    let Some(output) = to.unapproved() else {
        store.transition(work, run, moved, run_micros).await?;
        return Ok(None);
    };
    let ended = store
        .end(work, (project, run), moved, (output, run_micros))
        .await?
        .ok_or(FinishError::NotRunning)?;
    tell(sessions, work, project, &ended).await?;
    Ok(Some(to))
}

/// The person `run` acts for, the only one who answers its steps' approvals, read as part of
/// `work`, which holds the run's row until it ends.
pub async fn hold_person(
    store: &impl RunStore,
    work: &mut Work,
    run: &RunId,
) -> Result<Option<PersonId>, StoreError> {
    Ok(store.hold(work, run).await?.and_then(|(_, person)| person))
}

/// Lets the approved step `step` of `run` leave, as part of `work` that holds the run's row, and
/// queues the run if its attempt already ended waiting; a run still running is queued by its
/// attempt's report instead. An approval opened before steps names none, and queues its run.
pub async fn allow_step(
    store: &impl RunStore,
    work: &mut Work,
    (run, step): (&RunId, Option<&StepId>),
) -> Result<(), StoreError> {
    if let Some(step) = step {
        let moved = (StepState::Waiting, StepState::Allowed);
        store.move_step(work, step, moved).await?;
    }
    let queued = (RunState::Waiting, RunState::Queued);
    store.transition(work, run, queued, 0).await.map(drop)
}

/// Ends, as part of `work` that holds the run's row, the run whose step `step` was rejected or
/// whose approval expired, as `ended` says, `Rejected` or `Expired`: the step ends so, and so does
/// the run if its attempt already ended waiting, its session told; a run still running ends once
/// its attempt reports that it waits. Whether the run ended now, so its end is recorded.
pub async fn end_step(
    (store, sessions): (&impl RunStore, &dyn Sessions),
    work: &mut Work,
    project: &ProjectId,
    (run, step): (&RunId, Option<&StepId>),
    ended: RunState,
) -> Result<bool, StoreError> {
    let Some(output) = ended.unapproved() else {
        return Ok(false);
    };
    if let Some(step) = step {
        let to = if ended == RunState::Rejected {
            StepState::Rejected
        } else {
            StepState::Expired
        };
        store
            .move_step(work, step, (StepState::Waiting, to))
            .await?;
    }
    let moved = (RunState::Waiting, ended);
    let Some(stopped) = store.end(work, (project, run), moved, (output, 0)).await? else {
        return Ok(false);
    };
    tell(sessions, work, project, &stopped).await?;
    Ok(true)
}
