//! The record's use cases: recording a call before it leaves, only while runs' rule on a run's
//! calls allows it, recording what happened and who did it, and counting the refused sign-ins of a
//! person. A model call and its outcome are recorded in `models`.

mod acts;
mod models;

pub use acts::{record_act, record_failed_runs, settled};
pub use models::{
    ModelCallError, OutcomeError, lose_model_call, model_call_limit, model_calls_settled,
    record_model_call, record_outcome, session_model_steps,
};

use crate::database::{StoreError, Work};
use crate::governance::{Endpoint, ToolName};
use crate::ids::{ProjectId, RunId};
use crate::runs::{CallFacts, Refusal, judge};

use super::domain::{EntryKind, revocation};
use super::ports::{Allowance, NewEntry, RecordStore, RunCheck, Vouched};

#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error("refused: {}", .0.as_str())]
    Refused(Refusal),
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

/// A call a run asks to have recorded: where it goes, its sequence within the run, and its body.
pub struct Asked<'a> {
    pub endpoint: &'a Endpoint,
    pub sequence: u32,
    pub body: &'a str,
}

/// The facts that decide `run`'s call of `named` by `tool`, read as part of `work`; `None` when the
/// tool does not use the endpoint.
async fn facts_in(
    (store, allowance): (&impl RecordStore, &impl Allowance),
    work: &mut Work,
    (run, tool): (&RunId, &ToolName),
    (connector, name): (&str, &str),
) -> Result<Option<CallFacts>, StoreError> {
    let Some((endpoint, grant)) = allowance.called(work, tool, (connector, name)).await? else {
        return Ok(None);
    };
    let credential = allowance.credential(work, connector).await?;
    let writes = allowance.writes(work, tool).await?;
    let sent = store.sent(work, run).await?;
    Ok(Some(CallFacts {
        endpoint,
        grant,
        credential,
        writes,
        sent,
    }))
}

/// The facts that decide a call `run` asks for before it asks to have it recorded, read together
/// as the record reads them; `None` when its tool does not use the endpoint.
pub async fn call_facts(
    stores: (&impl RecordStore, &impl Allowance),
    (project, run, tool): (&ProjectId, &RunId, &ToolName),
    named: (&str, &str),
) -> Result<Option<CallFacts>, StoreError> {
    let mut work = stores.0.begin(project).await?;
    facts_in(stores, &mut work, (run, tool), named).await
}

/// Records the call `run` is about to send, with its body as its content, only while the run is
/// running and runs' rule on its calls allows it: an endpoint its tool uses, exactly as it uses it,
/// with a Grant that applies and a live credential, as the run's next call, up to the most calls,
/// and at most one write. `egress` sends it only once this returns the entry's id. A call a
/// revocation refuses leaves one entry naming its run and the revocation.
///
/// What decides it is read and the entry written in one transaction, which holds the connector's
/// calls from before they are read until it commits: a revocation holds them alone, so it either
/// ended before they are read, and the call is refused, or waits until the call is recorded, and
/// counts it. A run's calls are recorded one sequence after another, once each, so two asked at
/// once never both pass as its next or as its one write.
pub async fn record_call(
    (store, runs, allowance): (&impl RecordStore, &impl RunCheck, &impl Allowance),
    project: &ProjectId,
    run: &RunId,
    asked: Asked<'_>,
) -> Result<i64, RecordError> {
    let Some(tool) = runs.running_tool(project, run).await? else {
        return Err(RecordError::Refused(Refusal::NotRunning));
    };
    let endpoint = asked.endpoint;
    let mut work = store.hold(project, &endpoint.connector).await?;
    let named = (endpoint.connector.as_str(), endpoint.name.as_str());
    let facts = facts_in((store, allowance), &mut work, (run, &tool), named).await?;
    let Some(facts) = facts.filter(|facts| facts.endpoint == *endpoint) else {
        return Err(RecordError::Refused(Refusal::NotUsed));
    };
    if let Err(refusal) = judge(&facts, asked.sequence) {
        let judged = (&facts, refusal);
        return refuse(store, work, (project, run), asked.sequence, judged).await;
    }
    let entry = NewEntry {
        run: Some(run),
        endpoint: Some(endpoint),
        sequence: Some(i32::try_from(asked.sequence).unwrap_or(i32::MAX)),
        content: Some(asked.body),
        ..entry(EntryKind::ExternalCall)
    };
    let appended = store.append_once(&mut work, project, entry).await?;
    let id = appended.ok_or(RecordError::Recorded)?;
    work.commit().await?;
    Ok(id)
}

/// Appends, as part of `work`, the entry of `run`'s call of `sequence`, which `facts` decided,
/// refused for `refusal`, when a revocation of its Grant or its connector's credential caused it, naming the
/// run and the revocation, once however often the call is asked for again; whether a revocation
/// caused it. Any other refusal leaves nothing.
async fn append_refusal(
    store: &impl RecordStore,
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    sequence: u32,
    (facts, refusal): (&CallFacts, Refusal),
) -> Result<bool, StoreError> {
    let revoked = matches!(refusal, Refusal::NoGrant | Refusal::CredentialRevoked)
        .then(|| revocation(&facts.grant, &facts.credential))
        .flatten();
    let Some(revoked) = revoked else {
        return Ok(false);
    };
    let entry = NewEntry {
        run: Some(run),
        endpoint: Some(&facts.endpoint),
        sequence: Some(i32::try_from(sequence).unwrap_or(i32::MAX)),
        revocation: Some(&revoked),
        ..entry(EntryKind::CallRefused)
    };
    store.append_once(work, project, entry).await?;
    Ok(true)
}

/// Refuses `run`'s call of `sequence` for `refusal`, once its refusal is recorded in `work` when a
/// revocation caused it.
async fn refuse(
    store: &impl RecordStore,
    mut work: Work,
    ids: (&ProjectId, &RunId),
    sequence: u32,
    judged: (&CallFacts, Refusal),
) -> Result<i64, RecordError> {
    if append_refusal(store, &mut work, ids, sequence, judged).await? {
        work.commit().await?;
        return Err(RecordError::Revoked);
    }
    Err(RecordError::Refused(judged.1))
}

/// Records that the call route refused `run`'s call of `sequence`, which `facts` decided, for
/// `refusal`: an entry naming the run and the revocation when a revocation caused it, once,
/// as the record does when it refuses the call itself; nothing otherwise.
pub async fn record_refusal(
    store: &impl RecordStore,
    (project, run): (&ProjectId, &RunId),
    sequence: u32,
    (facts, refusal): (&CallFacts, Refusal),
) -> Result<(), StoreError> {
    let mut work = store.begin(project).await?;
    if append_refusal(store, &mut work, (project, run), sequence, (facts, refusal)).await? {
        work.commit().await?;
    }
    Ok(())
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
