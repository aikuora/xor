//! The record's use cases: recording a call before it leaves, recording what happened, and
//! counting the refused sign-ins of a person.

use crate::database::StoreError;
use crate::governance::Endpoint;
use crate::ids::{ProjectId, RunId};

use super::domain::{EntryKind, may_record};
use super::ports::{NewEntry, RecordStore, RunCheck, Vouched};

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
        run: Some(run),
        person: None,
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
        run: Some(run),
        person: None,
        kind,
        endpoint: None,
        outcome,
        content: None,
    };
    store.append(project, entry).await.map(drop)
}

/// Records that the person `issuer` vouched for as `subject` was refused a session in console.
pub async fn record_refused_sign_in(
    store: &impl RecordStore,
    project: &ProjectId,
    issuer: &str,
    subject: &str,
) -> Result<(), StoreError> {
    let entry = NewEntry {
        run: None,
        person: Some(Vouched { issuer, subject }),
        kind: EntryKind::SignInRefused,
        endpoint: None,
        outcome: None,
        content: None,
    };
    store.append(project, entry).await.map(drop)
}

/// How many sign-ins of the person `issuer` vouched for as `subject` were refused and recorded in
/// the last `seconds`.
pub async fn refused_sign_ins(
    store: &impl RecordStore,
    project: &ProjectId,
    issuer: &str,
    subject: &str,
    seconds: u32,
) -> Result<u32, StoreError> {
    let person = Vouched { issuer, subject };
    store
        .count_about(project, EntryKind::SignInRefused, person, seconds)
        .await
}
