//! A run's attempts in the record: its first start, once, which counts its tool call, and how each
//! attempt ended, with the compute it spent, each in the transaction that hands the run out or
//! takes its end, so a run handed out or ended is never kept without its entry and its usage.

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId, RunId};
use crate::metering::Execution;
use crate::runs::RunState;

use super::super::domain::EntryKind;
use super::super::ports::{Meter, NewEntry, RecordStore};
use super::entry;

/// Records, as part of `work`, that `run` started, once however often it is handed out again,
/// naming the person it acts for as who asked, and counts its tool call then, for that person.
pub async fn record_started(
    (store, meter): (&impl RecordStore, &impl Meter),
    work: &mut Work,
    project: &ProjectId,
    (run, person): (&RunId, Option<&PersonId>),
) -> Result<(), StoreError> {
    let started = NewEntry {
        run: Some(run),
        asked: person,
        ..entry(EntryKind::RunStarted)
    };
    let Some(id) = store.append_once(work, project, started).await? else {
        return Ok(());
    };
    meter
        .execution(work, project, (id, person), Execution::ToolCall)
        .await
}

/// Records, as part of `work`, how one attempt of `run` ended, as the state its outcome gives the
/// run: `waiting` at a call that waits for its approval, or the run's end, naming the person the
/// run acts for as who asked; and meters the `run_micros` it spent in `sandbox` against that
/// entry, for that person. The work
/// is the one that moves the run out of `running`, which happens once per attempt, so each attempt
/// leaves one entry.
pub async fn record_attempt(
    (store, meter): (&impl RecordStore, &impl Meter),
    work: &mut Work,
    project: &ProjectId,
    (run, person): (&RunId, Option<&PersonId>),
    (ended, run_micros): (RunState, u64),
) -> Result<(), StoreError> {
    let (kind, outcome) = match ended {
        RunState::Waiting => (EntryKind::RunWaiting, None),
        ended => (EntryKind::RunFinished, Some(ended.as_str())),
    };
    let attempt = NewEntry {
        run: Some(run),
        outcome,
        asked: person,
        ..entry(kind)
    };
    let id = store.append_in(work, project, attempt).await?;
    meter.compute(work, project, (id, person), run_micros).await
}
