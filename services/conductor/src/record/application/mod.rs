//! The record's use cases: recording a call before it leaves, and recording what happened.

use crate::database::StoreError;
use crate::governance::Endpoint;
use crate::ids::{ProjectId, RunId};

use super::domain::{EntryKind, may_record};
use super::ports::{NewEntry, RecordStore, RunCheck};

#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error("the run is not running, or the call is not its own")]
    NotItsCall,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Records the call `run` is about to send, with `body` as its content. `egress` sends it only
/// once this returns the entry's id.
pub async fn record_call(
    store: &impl RecordStore,
    runs: &impl RunCheck,
    project: &ProjectId,
    run: &RunId,
    call: (&Endpoint, &str),
) -> Result<i64, RecordError> {
    let (endpoint, body) = call;
    let running = runs.running_endpoint(project, run).await?;
    if !may_record(running.as_ref(), endpoint) {
        return Err(RecordError::NotItsCall);
    }
    let entry = NewEntry {
        run,
        kind: EntryKind::ExternalCall,
        endpoint: Some(endpoint),
        outcome: None,
        content: Some(body),
    };
    Ok(store.append(project, entry).await?)
}

/// Records an approval or the end of a run.
pub async fn record_event(
    store: &impl RecordStore,
    project: &ProjectId,
    run: &RunId,
    kind: EntryKind,
    outcome: Option<&str>,
) -> Result<(), StoreError> {
    let entry = NewEntry {
        run,
        kind,
        endpoint: None,
        outcome,
        content: None,
    };
    store.append(project, entry).await.map(drop)
}
