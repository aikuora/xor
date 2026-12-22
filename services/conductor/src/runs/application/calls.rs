//! Deciding each call a running run asks for as a step of the run, the first time it asks and on
//! every replay, and the record's reading and marking of a run's steps.

use std::collections::BTreeSet;

use crate::database::{StoreError, Work, unknown};
use crate::governance::{Endpoint, Opening};
use crate::ids::{ProjectId, RunId, StepId};

use super::super::domain::{
    CallFacts, FactsError, Held, Next, Refusal, Step, StepDecision, StepState, Steps, canonical,
    exact_effect, next,
};
use super::super::ports::{CallChecks, Governor, NewStep, RunStore, Sessions};

/// A call a run asks for: its sequence within the run, the endpoint as `<connector>.<endpoint>`,
/// and the body it would send.
pub struct Asked<'a> {
    pub sequence: u32,
    pub endpoint: &'a str,
    pub body: &'a str,
}

/// A call let out as its step, to its endpoint, with the facts its endpoint declares in the body,
/// `None` for a Grant kept without a declaration, and its step's facts in canonical form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sending {
    pub endpoint: Endpoint,
    pub step: StepId,
    pub body_facts: Option<BTreeSet<String>>,
    pub facts: String,
}

/// What the call route answers a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decided {
    /// The call may leave as its step.
    Send(Sending),
    /// The call's step was answered in an earlier attempt; this is its answer, and nothing leaves.
    Replay(protocol::Answer),
    /// The call writes and waits for its approval; the run's attempt ends.
    Wait,
    Refused(Refusal),
}

#[derive(Debug, thiserror::Error)]
pub enum AskError {
    /// The body is not the call's facts, so the call is refused before any step is saved.
    #[error(transparent)]
    Facts(#[from] FactsError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Decides `asked`, the call `run` asks for. Its body's facts are read in canonical form with the
/// endpoint's declaration; the run's row is held while its step at that sequence is read and,
/// the first time, saved, so two calls of one sequence never both pass. A read is let out at once;
/// a write waits for the approval of the person the run acts for, who alone answers it, and the
/// session whose step started the run is told. A replay gets each answered step's answer back, the
/// approved step sent, and a refusal for a call that differs from its step or a step sent with no
/// answer known. A call after a step that waits waits too, unsaved. Each refusal, a body that is
/// not the call's facts among them, is recorded once the run's row is let go, as the record
/// records it: one a revocation caused with the revocation, any other with the person the run acts
/// for, within the record's cap. The record checks a call it may send again before it leaves.
pub async fn ask_call(
    ports: Deciders<'_, impl RunStore, impl CallChecks, impl Governor>,
    (project, run): (&ProjectId, &RunId),
    asked: Asked<'_>,
) -> Result<Decided, AskError> {
    let (store, checks, _, _) = ports;
    let (facts, canonical) = match read_call((store, checks), (project, run), &asked).await? {
        Ok(read) => read,
        Err(refusal) => return Ok(Decided::Refused(refusal)),
    };
    let call = (asked.sequence, &facts, canonical.as_str());
    let decided = decide_held(ports, (project, run), call).await?;
    if let Decided::Refused(refusal) = decided {
        checks
            .refused((project, run), asked.sequence, (&facts, refusal))
            .await?;
    }
    Ok(decided)
}

/// What decides a call: where runs and their steps are kept, the checks of each call, governance,
/// and the sessions a run's wait is told to.
type Deciders<'a, S, C, G> = (&'a S, &'a C, &'a G, &'a dyn Sessions);

/// The facts of `asked` as its run's tool uses its endpoint, and its body's facts in canonical
/// form; the refusal when the run is not running or its tool does not use the endpoint, or the
/// error when its body is not its facts, each recorded with the person the run acts for.
async fn read_call(
    (store, checks): (&impl RunStore, &impl CallChecks),
    (project, run): (&ProjectId, &RunId),
    asked: &Asked<'_>,
) -> Result<Result<(CallFacts, String), Refusal>, AskError> {
    let Some(tool) = store.running_tool(project, run).await? else {
        return unread(checks, (project, run), Refusal::NotRunning).await;
    };
    let facts = match asked.endpoint.split_once('.') {
        Some(named) => checks.facts((project, run, &tool), named).await?,
        None => None,
    };
    let Some(facts) = facts else {
        return unread(checks, (project, run), Refusal::NotUsed).await;
    };
    match canonical(asked.body, facts.body_facts.as_ref()) {
        Ok(canonical) => Ok(Ok((facts, canonical))),
        Err(error) => {
            checks
                .refused_call((project, run), facts_reason(error))
                .await?;
            Err(AskError::Facts(error))
        }
    }
}

/// Records that `run`'s call was refused for being over its limits, before it was read, with the
/// person the run acts for, within the record's cap.
pub async fn refuse_over_limits(
    checks: &impl CallChecks,
    ids: (&ProjectId, &RunId),
) -> Result<(), StoreError> {
    checks.refused_call(ids, "over_limits").await
}

/// `refusal`, of a call refused before its facts were read, once it is recorded.
async fn unread<T>(
    checks: &impl CallChecks,
    ids: (&ProjectId, &RunId),
    refusal: Refusal,
) -> Result<Result<T, Refusal>, AskError> {
    checks.refused_call(ids, refusal.as_str()).await?;
    Ok(Err(refusal))
}

/// Why a body that is not its call's facts was refused, as the record keeps it.
fn facts_reason(error: FactsError) -> &'static str {
    match error {
        FactsError::NotJson => "not_json",
        FactsError::NotAnObject => "not_an_object",
        FactsError::Undeclared => "undeclared",
        FactsError::Duplicate => "duplicate",
        FactsError::NotShortest => "not_shortest",
        FactsError::Inexact => "inexact",
        FactsError::TooDeep => "too_deep",
    }
}

/// Decides the call of `sequence` with `facts` and its `canonical` facts in one transaction that
/// holds its run's row while the run is running, saving it the first time.
async fn decide_held(
    ports: Deciders<'_, impl RunStore, impl CallChecks, impl Governor>,
    (project, run): (&ProjectId, &RunId),
    call: (u32, &CallFacts, &str),
) -> Result<Decided, StoreError> {
    let store = ports.0;
    let mut work = store.begin(project).await?;
    let Some(held) = store.hold_running(&mut work, run).await? else {
        return Ok(Decided::Refused(Refusal::NotRunning));
    };
    let steps = store.step_at(&mut work, run, call.0).await?;
    let decided = follow(ports, &mut work, (project, run, &held), &steps, call).await?;
    work.commit().await?;
    Ok(decided)
}

/// Follows, as part of `work`, what `next` makes of the call given its run's `steps`.
async fn follow(
    (store, checks, governor, sessions): Deciders<
        '_,
        impl RunStore,
        impl CallChecks,
        impl Governor,
    >,
    work: &mut Work,
    held: (&ProjectId, &RunId, &Held),
    steps: &Steps,
    (sequence, facts, canonical): (u32, &CallFacts, &str),
) -> Result<Decided, StoreError> {
    Ok(match next(steps, (sequence, canonical), facts) {
        Next::Send(step) => sending(facts, step, canonical),
        Next::Replay(step) => checks
            .answer(work, &step)
            .await?
            .map_or(Decided::Refused(Refusal::Uncertain), Decided::Replay),
        Next::Wait => Decided::Wait,
        Next::Save(decision) => {
            let call = (sequence, facts, canonical, decision);
            save((store, governor, sessions), work, held, call).await?
        }
        Next::Refused(refusal) => Decided::Refused(refusal),
    })
}

/// Saves the call of `sequence` as the run's next step, decided `decision`, as part of `work`: a
/// read is sent, and a write waits for an approval opened for it, which the session whose step
/// started the run is told of, with the tree it is shown in.
async fn save(
    (store, governor, sessions): (&impl RunStore, &impl Governor, &dyn Sessions),
    work: &mut Work,
    (project, run, held): (&ProjectId, &RunId, &Held),
    (sequence, facts, canonical, decision): (u32, &CallFacts, &str, StepDecision),
) -> Result<Decided, StoreError> {
    let new = NewStep {
        run,
        sequence,
        endpoint: &facts.endpoint,
        facts: canonical,
        decision,
    };
    let step = store.save_step(work, project, new).await?;
    if decision == StepDecision::Send {
        return Ok(sending(facts, step, canonical));
    }
    let effect = exact_effect(&held.tool, &facts.endpoint, canonical)
        .map_err(|error| unknown(&error.to_string()))?;
    let opening = Opening {
        run,
        step: &step,
        person: held.person.as_ref(),
        session: held.session.as_ref().map(|(session, _)| session),
        tool: &held.tool,
        endpoint: &facts.endpoint,
        facts: canonical,
        effect: &effect,
    };
    let opened = governor.open_approval(work, project, opening).await?;
    store.wait_for(work, &step, &opened.approval).await?;
    if let Some((session, session_step)) = &held.session {
        let waits = (sequence, &opened.approval, &opened.tree);
        sessions
            .run_waits(work, project, (session, session_step), waits)
            .await?;
    }
    Ok(Decided::Wait)
}

/// The call `facts` decide let out as `step`, with `canonical`, its facts, which are its step's.
fn sending(facts: &CallFacts, step: StepId, canonical: &str) -> Decided {
    Decided::Send(Sending {
        endpoint: facts.endpoint.clone(),
        step,
        body_facts: facts.body_facts.clone(),
        facts: canonical.to_owned(),
    })
}

/// The step `step` of `run`, read as part of `work`.
pub async fn step_of(
    store: &impl RunStore,
    work: &mut Work,
    run: &RunId,
    step: &StepId,
) -> Result<Option<Step>, StoreError> {
    store.step(work, run, step).await
}

/// Moves `step` from one state to another, as part of `work`: sent once its call is recorded,
/// answered or uncertain once its outcome is; false when it was not in the first.
pub async fn mark_step(
    store: &impl RunStore,
    work: &mut Work,
    step: &StepId,
    moved: (StepState, StepState),
) -> Result<bool, StoreError> {
    store.move_step(work, step, moved).await
}
