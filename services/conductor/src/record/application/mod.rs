//! The record's use cases: recording a call before it leaves, only while its Grant and its
//! connector's credential allow it, recording what happened and who did it, and counting the
//! refused sign-ins of a person. A model call and its outcome are recorded in `models`.

mod acts;
mod models;

pub use acts::{record_act, record_failed_runs, settled};
pub use models::{
    ModelCallError, OutcomeError, model_calls_settled, record_model_call, record_outcome,
};

use crate::database::StoreError;
use crate::governance::{Endpoint, Standing};
use crate::ids::{ProjectId, RevocationId, RunId};

use super::domain::{EntryKind, FIRST_SEQUENCE, allowed, may_record};
use super::ports::{Allowance, NewEntry, RecordStore, RunCheck, Vouched};

#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error("the run is not running, or the call is not its own")]
    NotItsCall,
    #[error(
        "no Grant of the run's tool applies to the call, or its connector has no live credential"
    )]
    NotAllowed,
    #[error("refused: what the call needed was revoked")]
    Revoked,
    #[error("refused: the run's call of this sequence is recorded already")]
    Recorded,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// An entry with nothing set but its kind.
fn entry(kind: EntryKind) -> NewEntry<'static> {
    NewEntry {
        run: None,
        person: None,
        actor: None,
        revocation: None,
        kind,
        endpoint: None,
        sequence: None,
        model: None,
        finish: None,
        outcome: None,
        content: None,
    }
}

/// Records the call `run` is about to send, with `body` as its content, only while the run is
/// running, the call is its own, a Grant of its tool applies to it and its connector has a live
/// credential, and once per sequence of the run. `egress` sends it only once this returns the
/// entry's id. A call a revocation refuses leaves one entry naming its run and the revocation.
///
/// The Grant and the credential are read and the entry written in one transaction, which holds the
/// connector's calls from before they are read until it commits: a revocation holds them alone,
/// so it either ended before they are read, and the call is refused, or waits until the call is
/// recorded, and counts it.
pub async fn record_call(
    (store, runs, allowance): (&impl RecordStore, &impl RunCheck, &impl Allowance),
    project: &ProjectId,
    run: &RunId,
    call: (&Endpoint, &str),
) -> Result<i64, RecordError> {
    let (endpoint, body) = call;
    let running = runs.running_endpoint(project, run).await?;
    let Some((tool, own)) = running.filter(|(_, own)| may_record(Some(own), endpoint)) else {
        return Err(RecordError::NotItsCall);
    };
    let mut work = store.hold(project, &own.connector).await?;
    let grant = allowance.grant(&mut work, &tool, &own).await?;
    let credential = allowance.credential(&mut work, &own.connector).await?;
    let revoked = revoked(&grant, &credential)?;
    let entry = call_entry(run, (endpoint, body), revoked.as_ref());
    let appended = store.append_once(&mut work, project, entry).await?;
    let id = appended.ok_or(RecordError::Recorded)?;
    work.commit().await?;
    revoked.map_or(Ok(id), |_| Err(RecordError::Revoked))
}

/// The revocation that refuses a call allowed by `grant` and `credential` but for it, if any; a
/// call neither allows is refused with nothing recorded.
fn revoked(grant: &Standing, credential: &Standing) -> Result<Option<RevocationId>, RecordError> {
    match allowed(grant, credential) {
        Ok(()) => Ok(None),
        Err(None) => Err(RecordError::NotAllowed),
        Err(Some(revocation)) => Ok(Some(revocation)),
    }
}

/// The entry of `run`'s call: the call with `body` as its content, or, once `revoked` refused it,
/// the refusal naming that revocation.
fn call_entry<'a>(
    run: &'a RunId,
    (endpoint, body): (&'a Endpoint, &'a str),
    revoked: Option<&'a RevocationId>,
) -> NewEntry<'a> {
    match revoked {
        None => NewEntry {
            run: Some(run),
            endpoint: Some(endpoint),
            sequence: Some(FIRST_SEQUENCE),
            content: Some(body),
            ..entry(EntryKind::ExternalCall)
        },
        Some(revocation) => NewEntry {
            run: Some(run),
            endpoint: Some(endpoint),
            revocation: Some(revocation),
            ..entry(EntryKind::CallRefused)
        },
    }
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
        outcome,
        ..entry(kind)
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
        person: Some(Vouched { issuer, subject }),
        ..entry(EntryKind::SignInRefused)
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
