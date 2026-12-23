//! Model calls in the record: each recorded before it leaves, only as the current model step of a
//! running turn, on the newest version's provider and model for its agent, with a live key for the
//! provider's name and kind; its outcome recorded once, with its usage, requeueing the session's
//! turn; and, for a key's revocation, every call without an outcome marked uncertain once `egress`
//! can no longer post one.

use protocol::{ModelCallOutcome, ModelProvider, Usage};

use crate::database::{StoreError, Work};
use crate::ids::{AgentSessionId, ProjectId, RevocationId};

use super::super::domain::{
    EntryKind, KeptOutcome, KeptStep, ModelCall, ModelCallTime, ModelRefusal, Observed,
    SessionStep, answer_content, judge_model_call,
};
use super::super::ports::{Agents, Allowance, Meter, NewEntry, RecordStore, SessionSteps, Turns};
use super::entry;

/// How many exchanges through `link` may still come after a model call is recorded, besides its
/// answer: `egress` may still be waiting on the record's answer, then opens the key in `vault`,
/// and posts the outcome once the answer ends. Each fails once it outlives `link`'s call time
/// limit.
const EXCHANGES_AROUND_ANSWER: u32 = 3;

/// How long after a model call is recorded `egress`, reading answers for `time`, may still post
/// its outcome, in seconds.
pub fn model_call_limit(time: ModelCallTime) -> u32 {
    let exchange = u32::try_from(link::CALL_TIME_LIMIT.as_secs()).unwrap_or(u32::MAX);
    exchange
        .saturating_mul(EXCHANGES_AROUND_ANSWER)
        .saturating_add(time.seconds())
}

#[derive(Debug, thiserror::Error)]
pub enum ModelCallError {
    #[error(transparent)]
    Refused(#[from] ModelRefusal),
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, thiserror::Error)]
pub enum OutcomeError {
    #[error("no call of that kind is recorded as that entry in the project")]
    NotFound,
    #[error("the call has its outcome already")]
    Recorded,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The ports a model call is recorded through.
pub type ModelPorts<'a, S, A, G> = (&'a S, &'a A, &'a G, &'a dyn Turns);

/// Records `call` before it leaves, with its prompt's `fingerprint` as its content and its
/// session's person as who acts, and answers the entry's id; `egress` sends it only then. A refused call leaves an entry naming its session, why
/// it was refused and, when a revocation refused it, the revocation.
///
/// What it checks is read and the entry written in one work, which holds the session's row and the
/// provider's calls shared, so a turn's step and the key's revocation each happen wholly before it
/// or after it.
pub async fn record_model_call<S: RecordStore, A: Allowance, G: Agents>(
    (store, allowance, agents, turns): ModelPorts<'_, S, A, G>,
    project: &ProjectId,
    (call, fingerprint): (&ModelCall, &str),
) -> Result<i64, ModelCallError> {
    let newest = agents.newest(project, &call.agent).await?;
    let mut work = store.hold_model(project, &call.provider.name).await?;
    let observed = Observed {
        current: turns
            .current_model_step(&mut work, project, &call.session)
            .await?,
        newest,
        key: allowance.model_key(&mut work, &call.provider).await?,
        recorded: store
            .model_call_recorded(&mut work, &call.session, &call.step)
            .await?,
    };
    let person = turns.person(&mut work, project, &call.session).await?;
    let judged = judge_model_call(call, &observed);
    let entry = match &judged {
        Ok(()) => NewEntry {
            model: Some(call),
            actor: person.as_ref(),
            asked: person.as_ref(),
            content: Some(fingerprint),
            ..entry(EntryKind::ModelCall)
        },
        Err(refusal) => NewEntry {
            model: Some(call),
            actor: person.as_ref(),
            asked: person.as_ref(),
            revocation: refusal.revocation(),
            outcome: Some(refusal.as_str()),
            ..entry(EntryKind::ModelCallRefused)
        },
    };
    let id = store.append_in(&mut work, project, entry).await?;
    work.commit().await?;
    judged.map(|()| id).map_err(ModelCallError::Refused)
}

/// Records the outcome of the model call recorded as `entry`, once: an answer, kept as erasable
/// content with its usage metered for the person of its session, or a failure with its code. The
/// outcome, its usage and the session's turn queued again commit together, so none is ever kept
/// without the others, and a second outcome changes nothing. The session's row is held before the
/// record's head is, so queueing the turn after the entry waits for nothing.
pub async fn record_outcome(
    (store, meter, turns): (&impl RecordStore, &impl Meter, &dyn Turns),
    project: &ProjectId,
    (entry_id, outcome): (i64, &ModelCallOutcome),
) -> Result<i64, OutcomeError> {
    let mut work = store.begin(project).await?;
    let call = held_call((store, turns), &mut work, project, entry_id).await?;
    let (new, usage, content) = outcome_entry(outcome);
    let new = NewEntry {
        model: Some(&call),
        content: content.as_deref(),
        ..new
    };
    let id = store
        .append_once(&mut work, project, new)
        .await?
        .ok_or(OutcomeError::Recorded)?;
    if let Some(usage) = usage {
        let answered = (id, &call.session);
        meter_tokens((meter, turns), &mut work, project, answered, usage).await?;
    }
    turns.requeue(&mut work, project, &call.session).await?;
    work.commit().await?;
    Ok(id)
}

/// The model call recorded as `entry_id`, read as part of `work`, which then holds its session's
/// row.
async fn held_call(
    (store, turns): (&impl RecordStore, &dyn Turns),
    work: &mut Work,
    project: &ProjectId,
    entry_id: i64,
) -> Result<ModelCall, OutcomeError> {
    let call = store
        .model_call(work, entry_id)
        .await?
        .ok_or(OutcomeError::NotFound)?;
    turns.hold(work, project, &call.session).await?;
    Ok(call)
}

/// Meters, as part of `work`, the tokens `usage` counts against the outcome entry `id` of a model
/// call of `session`, for the session's person.
async fn meter_tokens(
    (meter, turns): (&impl Meter, &dyn Turns),
    work: &mut Work,
    project: &ProjectId,
    (id, session): (i64, &AgentSessionId),
    usage: &Usage,
) -> Result<(), StoreError> {
    let person = turns.person(work, project, session).await?;
    meter
        .model_tokens(work, project, (id, person.as_ref()), usage)
        .await
}

/// The entry of `outcome`, the usage it reports, and what of it is kept as content.
fn outcome_entry(outcome: &ModelCallOutcome) -> (NewEntry<'_>, Option<&Usage>, Option<String>) {
    match outcome {
        ModelCallOutcome::Answered(answer) => (
            NewEntry {
                finish: Some(answer.finish.as_str()),
                ..entry(EntryKind::ModelCallAnswered)
            },
            Some(&answer.usage),
            Some(answer_content(answer)),
        ),
        ModelCallOutcome::Failed(failure) => (
            NewEntry {
                outcome: Some(failure.code.as_str()),
                ..entry(EntryKind::ModelCallFailed)
            },
            None,
            None,
        ),
    }
}

/// Whether every model call recorded through `provider`'s name and kind before `revocation` has its
/// outcome, or was recorded longer ago than `egress`, reading answers for `time`, may still take on
/// it, and is then marked uncertain, once, with no usage.
pub async fn model_calls_settled(
    store: &impl RecordStore,
    project: &ProjectId,
    (provider, revocation): (&ModelProvider, &RevocationId),
    time: ModelCallTime,
) -> Result<bool, StoreError> {
    let mut done = true;
    for (call, old) in store
        .open_model_calls(project, (provider, revocation), model_call_limit(time))
        .await?
    {
        if !old {
            done = false;
            continue;
        }
        let mut work = store.begin(project).await?;
        let uncertain = NewEntry {
            model: Some(&call),
            ..entry(EntryKind::ModelCallUncertain)
        };
        store.append_once(&mut work, project, uncertain).await?;
        work.commit().await?;
    }
    Ok(done)
}

/// Every model step of `session` whose session step starts with `prefix`, as the record keeps it,
/// each old once `egress`, reading answers for `time`, may no longer post its outcome.
pub async fn session_model_steps(
    store: &impl SessionSteps,
    project: &ProjectId,
    (session, prefix): (&AgentSessionId, &str),
    time: ModelCallTime,
) -> Result<Vec<KeptStep>, StoreError> {
    store
        .session_steps(project, (session, prefix), model_call_limit(time))
        .await
}

/// Marks the model step `kept` of `session` uncertain, with no usage, once it is old without an
/// outcome, so the next attempt asks again; false when it is not, or got its outcome first.
pub async fn lose_model_call(
    store: &impl RecordStore,
    project: &ProjectId,
    (session, kept): (&AgentSessionId, &KeptStep),
) -> Result<bool, StoreError> {
    let Some(step) = SessionStep::model(&kept.step) else {
        return Ok(false);
    };
    if !(kept.old && kept.outcome == KeptOutcome::Open) {
        return Ok(false);
    }
    let call = ModelCall {
        session: session.clone(),
        step,
        agent: kept.agent.clone(),
        provider: kept.provider.clone(),
        model: kept.model.clone(),
    };
    let mut work = store.begin(project).await?;
    let uncertain = NewEntry {
        model: Some(&call),
        ..entry(EntryKind::ModelCallUncertain)
    };
    let appended = store.append_once(&mut work, project, uncertain).await?;
    work.commit().await?;
    Ok(appended.is_some())
}
