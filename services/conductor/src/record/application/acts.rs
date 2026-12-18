//! What a project admin does, recorded with the person who did it, and what a revocation waits
//! on: every call recorded through what it revoked, until its run ended or the call outlived the
//! time a call may take, when it is marked uncertain.

use crate::database::StoreError;
use crate::governance::{Endpoint, Scope};
use crate::ids::{PersonId, ProjectId, RevocationId, RunId};

use super::super::domain::EntryKind;
use super::super::ports::{NewEntry, RecordStore, RunCheck};
use super::entry;

/// Records that `person` did what `kind` names, about `revocation` when it is one.
pub async fn record_act(
    store: &impl RecordStore,
    project: &ProjectId,
    kind: EntryKind,
    person: &PersonId,
    revocation: Option<&RevocationId>,
) -> Result<(), StoreError> {
    let entry = NewEntry {
        actor: Some(person),
        revocation,
        ..entry(kind)
    };
    store.append(project, entry).await.map(drop)
}

/// Records that each of `runs` ended failed, refused by `revocation` before it made its call.
pub async fn record_failed_runs(
    store: &impl RecordStore,
    project: &ProjectId,
    revocation: &RevocationId,
    runs: &[RunId],
) -> Result<(), StoreError> {
    for run in runs {
        let entry = NewEntry {
            run: Some(run),
            revocation: Some(revocation),
            outcome: Some("failed"),
            ..entry(EntryKind::RunFinished)
        };
        store.append(project, entry).await?;
    }
    Ok(())
}

/// Whether every call recorded through what `scope` covers is done with: its run ended, or the
/// call was recorded longer ago than a call may take, and is then marked uncertain, once.
pub async fn settled(
    store: &impl RecordStore,
    runs: &impl RunCheck,
    project: &ProjectId,
    scope: &Scope,
) -> Result<bool, StoreError> {
    let limit = u32::try_from(link::CALL_TIME_LIMIT.as_secs()).unwrap_or(u32::MAX);
    let mut done = true;
    for call in store.calls(project, &scope.connector, limit).await? {
        let Some(run) = runs.call_of(project, &call.run).await? else {
            continue;
        };
        if run.ended
            || call.uncertain
            || !scope.covers(&run.tool, &run.endpoint.connector, &run.endpoint.name)
        {
            continue;
        }
        if call.old {
            uncertain(store, project, &call.run, &run.endpoint).await?;
        } else {
            done = false;
        }
    }
    Ok(done)
}

/// Marks the call `run` recorded to `endpoint` uncertain.
async fn uncertain(
    store: &impl RecordStore,
    project: &ProjectId,
    run: &RunId,
    endpoint: &Endpoint,
) -> Result<(), StoreError> {
    let entry = NewEntry {
        run: Some(run),
        endpoint: Some(endpoint),
        ..entry(EntryKind::CallUncertain)
    };
    store.append(project, entry).await.map(drop)
}
