//! The record's use cases: recording a call before it leaves, only while runs' rule on a run's
//! calls allows it and as the step it is, recording what happened and who did it, and counting the
//! refused sign-ins of a person. A model call and its outcome are recorded in `models`, a
//! connector call's outcome in `outcomes`, an approval's answer and a person's refusals in `acts`,
//! and a run's first start and each attempt's end in `attempts`.

mod acts;
mod attempts;
mod models;
mod outcomes;

pub use acts::{
    Answered, Change, Refused, record_act, record_answer, record_call_refused,
    record_caller_refused, record_change, record_failed_runs, record_refused, settled,
};
pub use attempts::{record_attempt, record_started};
pub use models::{
    ModelCallError, OutcomeError, lose_model_call, model_call_limit, model_calls_settled,
    record_model_call, record_outcome, session_model_steps,
};
pub use outcomes::{record_call_outcome, step_answer};

use crate::database::{StoreError, Work};
use crate::governance::{Endpoint, ToolName};
use crate::ids::{PersonId, ProjectId, RunId, StepId};
use crate::metering::Execution;
use crate::runs::{CallFacts, Refusal, Step, StepState, canonical, judge};

use super::domain::{EntryKind, revocation};
use super::ports::{Allowance, Meter, NewEntry, RecordStore, RunCheck, Vouched};

#[derive(Debug, thiserror::Error)]
pub enum RecordError {
    #[error("refused: {}", .0.as_str())]
    Refused(Refusal),
    #[error("refused: what the call needed was revoked")]
    Revoked,
    #[error("refused: the run's call of this sequence is recorded and sent already")]
    Recorded,
    #[error(
        "refused: the call is no step its run may send now: none, or one that waits for its approval"
    )]
    NotAllowed,
    #[error("refused: the call differs from its step in its sequence, its endpoint or its facts")]
    Differs,
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl RecordError {
    /// Why the call was refused, as the record keeps it with the person the run acts for; none for
    /// a refusal a revocation caused, which its entry names with the revocation, nor for a store
    /// that failed.
    fn reason(&self) -> Option<&'static str> {
        match self {
            Self::Refused(refusal) => Some(refusal.as_str()),
            Self::Recorded => Some("sent_already"),
            Self::NotAllowed => Some("not_allowed"),
            Self::Differs => Some("differs"),
            Self::Revoked | Self::Store(_) => None,
        }
    }
}

/// An entry with nothing set but its kind.
fn entry(kind: EntryKind) -> NewEntry<'static> {
    NewEntry {
        run: None,
        person: None,
        actor: None,
        operator: None,
        version: None,
        revocation: None,
        kind,
        endpoint: None,
        sequence: None,
        step: None,
        model: None,
        finish: None,
        outcome: None,
        content: None,
        asked: None,
        approved_by: None,
        tree: None,
    }
}

/// A call a run asks to have recorded: its step, where it goes, its sequence within the run, and
/// its body.
pub struct Asked<'a> {
    pub step: &'a StepId,
    pub endpoint: &'a Endpoint,
    pub sequence: u32,
    pub body: &'a str,
}

/// The facts that decide a call of `named` by `tool`, read as part of `work`; `None` when the tool
/// does not use the endpoint.
async fn facts_in(
    allowance: &impl Allowance,
    work: &mut Work,
    tool: &ToolName,
    (connector, name): (&str, &str),
) -> Result<Option<CallFacts>, StoreError> {
    let Some(called) = allowance.called(work, tool, (connector, name)).await? else {
        return Ok(None);
    };
    let credential = allowance.credential(work, connector).await?;
    Ok(Some(CallFacts {
        endpoint: called.endpoint,
        effect: called.effect,
        body_facts: called.body_facts,
        grant: called.standing,
        credential,
    }))
}

/// The facts that decide a call a run of `tool` asks for before it asks to have it recorded, read
/// together as the record reads them; `None` when its tool does not use the endpoint.
pub async fn call_facts(
    (store, allowance): (&impl RecordStore, &impl Allowance),
    (project, tool): (&ProjectId, &ToolName),
    named: (&str, &str),
) -> Result<Option<CallFacts>, StoreError> {
    let mut work = store.begin(project).await?;
    facts_in(allowance, &mut work, tool, named).await
}

/// Whether `asked` is `step` as the call route saved it and may still send it: let out, never
/// sent, of the same sequence and endpoint, with the same facts in canonical form, which it answers.
fn sendable(
    step: Option<&Step>,
    asked: &Asked<'_>,
    facts: &CallFacts,
) -> Result<String, RecordError> {
    let step = step.ok_or(RecordError::NotAllowed)?;
    match step.state {
        StepState::Allowed => {}
        StepState::Waiting | StepState::Rejected | StepState::Expired => {
            return Err(RecordError::NotAllowed);
        }
        StepState::Sent | StepState::Answered | StepState::Uncertain => {
            return Err(RecordError::Recorded);
        }
    }
    let canonical =
        canonical(asked.body, facts.body_facts.as_ref()).map_err(|_| RecordError::Differs)?;
    if step.sequence != asked.sequence || !step.is(asked.endpoint, &canonical) {
        return Err(RecordError::Differs);
    }
    Ok(canonical)
}

/// A run's call as recorded: its entry, and its facts in canonical form, which, beside its
/// endpoint's method and path, are all of it that leaves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    pub entry: i64,
    pub facts: String,
}

/// The ports a run's call is recorded through.
pub type CallPorts<'a, S, R, A, M> = (&'a S, &'a R, &'a A, &'a M);

/// Records the call `run` is about to send, with its body as its content, only while the run is
/// running and runs' rule on its calls allows it: an endpoint its tool uses, exactly as it uses it,
/// with a Grant that applies and a live credential, as the step the call route saved and let out,
/// never sent before, with the same sequence and facts. `egress` sends it only once this returns
/// the entry's id and the call's facts, and only those facts. A call a revocation refuses leaves one entry naming its run and the revocation;
/// any other refusal is recorded with the person the run acts for, within the record's cap, once
/// the work that judged it is let go, and gets the same answer past the cap.
pub async fn record_call<S: RecordStore, R: RunCheck, A: Allowance, M: Meter>(
    ports: CallPorts<'_, S, R, A, M>,
    project: &ProjectId,
    run: &RunId,
    asked: Asked<'_>,
) -> Result<Sent, RecordError> {
    let (store, runs, _, _) = ports;
    let recorded = checked_call(ports, project, run, asked).await;
    if let Some(reason) = recorded.as_ref().err().and_then(RecordError::reason) {
        record_call_refused((store, runs), (project, run), reason).await?;
    }
    recorded
}

/// Records the call as `record_call` does, short of keeping a refusal with its person. What
/// decides it is read, the step marked sent, the entry written and the call metered once as an
/// execution for the person its run acts for in one transaction, which holds the
/// connector's calls from before they are read until it commits: a revocation holds them alone,
/// so it either ended before they are read, and the call is refused, or waits until the call is
/// recorded, and counts it. A step is marked sent once, so a resumed, retried or concurrent run
/// never sends it twice, nor counts it twice.
async fn checked_call<S: RecordStore, R: RunCheck, A: Allowance, M: Meter>(
    (store, runs, allowance, meter): CallPorts<'_, S, R, A, M>,
    project: &ProjectId,
    run: &RunId,
    asked: Asked<'_>,
) -> Result<Sent, RecordError> {
    let Some(tool) = runs.running_tool(project, run).await? else {
        return Err(RecordError::Refused(Refusal::NotRunning));
    };
    let endpoint = asked.endpoint;
    let mut work = store.hold(project, &endpoint.connector).await?;
    let named = (endpoint.connector.as_str(), endpoint.name.as_str());
    let facts = facts_in(allowance, &mut work, &tool, named).await?;
    let Some(facts) = facts.filter(|facts| facts.endpoint == *endpoint) else {
        return Err(RecordError::Refused(Refusal::NotUsed));
    };
    if let Err(refusal) = judge(&facts) {
        let judged = (&facts, refusal);
        return refuse(store, work, (project, run), asked.sequence, judged).await;
    }
    let ports = (store, runs, allowance, meter);
    let sent = append_sent(ports, &mut work, (project, run), (&asked, &facts)).await?;
    work.commit().await?;
    Ok(sent)
}

/// Marks the step sent and appends, as part of `work`, the entry of `run`'s call `asked`, naming
/// its step, the person who asked and, for an approved write, who approved it with which node of
/// which tree's version, the step's row held before the record's head is, and meters the call as
/// one execution for the person the run acts for, once, when it is the step the call route let
/// out with these `facts`: the entry's id and the call's facts.
async fn append_sent<S: RecordStore, R: RunCheck, A: Allowance, M: Meter>(
    (store, runs, allowance, meter): CallPorts<'_, S, R, A, M>,
    work: &mut Work,
    (project, run): (&ProjectId, &RunId),
    (asked, facts): (&Asked<'_>, &CallFacts),
) -> Result<Sent, RecordError> {
    let step = runs.step(work, (run, asked.step)).await?;
    let canonical = sendable(step.as_ref(), asked, facts)?;
    let person = runs.person_in(work, run).await?;
    let approved = approver(allowance, work, step).await?;
    let entry = NewEntry {
        run: Some(run),
        endpoint: Some(asked.endpoint),
        sequence: Some(i32::try_from(asked.sequence).unwrap_or(i32::MAX)),
        step: Some(asked.step),
        content: Some(asked.body),
        asked: person.as_ref(),
        approved_by: approved.as_ref().map(|(person, _, _)| person),
        tree: approved
            .as_ref()
            .map(|(_, version, node)| (*version, node.as_str())),
        ..entry(EntryKind::ExternalCall)
    };
    let sent = (StepState::Allowed, StepState::Sent);
    if !runs.mark(work, asked.step, sent).await? {
        return Err(RecordError::Recorded);
    }
    let appended = store.append_once(work, project, entry).await?;
    let id = appended.ok_or(RecordError::Recorded)?;
    let metered = (id, person.as_ref());
    meter
        .execution(work, project, metered, Execution::ExternalCall)
        .await?;
    Ok(Sent {
        entry: id,
        facts: canonical,
    })
}

/// Who approved `step`'s call, with which version and node of its tree, read as part of `work`; a
/// step that waited on no approval, as a read's does not, names no one.
async fn approver(
    allowance: &impl Allowance,
    work: &mut Work,
    step: Option<Step>,
) -> Result<Option<(PersonId, u32, String)>, StoreError> {
    match step.and_then(|step| step.approval) {
        Some(approval) => allowance.approved(work, &approval).await,
        None => Ok(None),
    }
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
) -> Result<Sent, RecordError> {
    if append_refusal(store, &mut work, ids, sequence, judged).await? {
        work.commit().await?;
        return Err(RecordError::Revoked);
    }
    Err(RecordError::Refused(judged.1))
}

/// Records that the call route refused `run`'s call of `sequence`, which `facts` decided, for
/// `refusal`: an entry naming the run and the revocation when a revocation caused it, once,
/// as the record does when it refuses the call itself; otherwise the refusal with the person the
/// run acts for, within the record's cap.
pub async fn record_refusal(
    (store, runs): (&impl RecordStore, &impl RunCheck),
    (project, run): (&ProjectId, &RunId),
    sequence: u32,
    (facts, refusal): (&CallFacts, Refusal),
) -> Result<(), StoreError> {
    let mut work = store.begin(project).await?;
    if append_refusal(store, &mut work, (project, run), sequence, (facts, refusal)).await? {
        return work.commit().await;
    }
    // The person's refusal is kept in a work of its own, which holds their refusals alone.
    drop(work);
    record_call_refused((store, runs), (project, run), refusal.as_str()).await
}

/// Records, as part of `work`, an event of `run` of `kind`, such as the approval of one of its
/// steps.
pub async fn record_event_in(
    store: &impl RecordStore,
    work: &mut Work,
    project: &ProjectId,
    (run, kind): (&RunId, EntryKind),
    outcome: Option<&str>,
) -> Result<(), StoreError> {
    let entry = NewEntry {
        run: Some(run),
        outcome,
        ..entry(kind)
    };
    store.append_in(work, project, entry).await.map(drop)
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
