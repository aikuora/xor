//! The use cases of runs: asking for a tool call, queueing it once approved, handing it out,
//! deciding each call it asks for, finishing it, reading it, and failing the runs a revocation
//! leaves without what they need.

use serde_json::Value;

use crate::database::{StoreError, Work};
use crate::governance::{DecideError, Endpoint, Grant, ToolName};
use crate::ids::{AgentSessionId, ApprovalId, ProjectId, RunId};

use super::domain::{
    Ended, Outcome, Refusal, RunCall, RunState, SessionRun, ToolCallView, Work as RunWork,
    exact_effect, judge,
};
use super::ports::{CallChecks, Finish, Governor, NewRun, RunRecorder, RunStore, Sessions};

/// A tool call accepted: its run, where it stands, and its approval when it waits for one.
#[derive(Debug)]
pub struct Accepted {
    pub run: RunId,
    pub state: RunState,
    pub approval: Option<ApprovalId>,
}

#[derive(Debug, thiserror::Error)]
pub enum FinishError {
    #[error("the run is not running")]
    NotRunning,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Stores a run for `tool` with `input`, only while every endpoint the tool uses has a Grant that
/// applies. When any of them writes, the run waits for the approval of its exact effect; nothing
/// hands it out until then.
pub async fn request_tool_call(
    store: &impl RunStore,
    governor: &impl Governor,
    project: &ProjectId,
    tool: &ToolName,
    input: &Value,
) -> Result<Accepted, DecideError> {
    start((store, governor), project, (tool, input), None).await
}

/// Asks for the tool call the session step `step` makes, as `request_tool_call` does, once: a
/// session step asking again gets the run it started, with its approval, which is opened then if
/// it never was.
pub async fn request_session_tool_call(
    (store, governor): (&impl RunStore, &impl Governor),
    project: &ProjectId,
    (tool, input): (&ToolName, &Value),
    step: (&AgentSessionId, &str),
) -> Result<Accepted, DecideError> {
    let Some(started) = store.of_session_step(project, step).await? else {
        return start((store, governor), project, (tool, input), Some(step)).await;
    };
    let approval = if started.state == RunState::Waiting {
        let opened = governor.approval_of(project, &started.run).await?;
        match opened {
            Some(approval) => Some(approval),
            None => Some(open(governor, project, &started.run, (tool, input)).await?),
        }
    } else {
        None
    };
    Ok(Accepted {
        run: started.run,
        state: started.state,
        approval,
    })
}

async fn start(
    (store, governor): (&impl RunStore, &impl Governor),
    project: &ProjectId,
    (tool, input): (&ToolName, &Value),
    session: Option<(&AgentSessionId, &str)>,
) -> Result<Accepted, DecideError> {
    let grants = governor.decide(project, tool).await?;
    let state = RunState::first(grants.iter().any(Grant::needs_approval));
    let new = NewRun {
        tool,
        input,
        state,
        session,
    };
    let run = store.create(project, new).await?;
    let approval = if state == RunState::Waiting {
        Some(open(governor, project, &run, (tool, input)).await?)
    } else {
        None
    };
    Ok(Accepted {
        run,
        state,
        approval,
    })
}

async fn open(
    governor: &impl Governor,
    project: &ProjectId,
    run: &RunId,
    (tool, input): (&ToolName, &Value),
) -> Result<ApprovalId, StoreError> {
    governor
        .open_approval(project, run, &exact_effect(tool, input))
        .await
}

/// The run the session step `step` started, if one did.
pub async fn session_run(
    store: &impl RunStore,
    project: &ProjectId,
    step: (&AgentSessionId, &str),
) -> Result<Option<SessionRun>, StoreError> {
    store.of_session_step(project, step).await
}

/// Every run a step of `session` started, oldest first.
pub async fn session_runs(
    store: &impl RunStore,
    project: &ProjectId,
    session: &AgentSessionId,
) -> Result<Vec<SessionRun>, StoreError> {
    store.of_session(project, session).await
}

/// Queues a waiting run once its approval is given. A run that is not waiting stays as it is.
pub async fn queue(
    store: &impl RunStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<(), StoreError> {
    store
        .transition(project, run, RunState::Waiting, RunState::Queued)
        .await
        .map(drop)
}

pub async fn hand_out_work(
    store: &impl RunStore,
    project: &ProjectId,
) -> Result<Option<RunWork>, StoreError> {
    store.claim(project).await
}

/// Decides the call of `sequence` to `endpoint`, `<connector>.<endpoint>`, that `run` asks for:
/// the endpoint it may send to, or why it may not. Only a refusal a revocation caused is recorded,
/// as the record records it; the record checks a call it may send again before it leaves.
pub async fn ask_call(
    (store, checks): (&impl RunStore, &impl CallChecks),
    (project, run): (&ProjectId, &RunId),
    (sequence, endpoint): (u32, &str),
) -> Result<Result<Endpoint, Refusal>, StoreError> {
    let Some(tool) = store.running_tool(project, run).await? else {
        return Ok(Err(Refusal::NotRunning));
    };
    let Some(named) = endpoint.split_once('.') else {
        return Ok(Err(Refusal::NotUsed));
    };
    let Some(facts) = checks.facts((project, run, &tool), named).await? else {
        return Ok(Err(Refusal::NotUsed));
    };
    if let Err(refusal) = judge(&facts, sequence) {
        checks
            .refused((project, run), sequence, (&facts, refusal))
            .await?;
        return Ok(Err(refusal));
    }
    Ok(Ok(facts.endpoint))
}

/// Stores how a running run ended, tells the session that started it in the same transaction,
/// and records it.
pub async fn finish_run(
    (store, sessions): (&impl RunStore, &dyn Sessions),
    recorder: &impl RunRecorder,
    project: &ProjectId,
    run: &RunId,
    finish: Finish<'_>,
) -> Result<(), FinishError> {
    let outcome: Outcome = finish.outcome;
    let mut work = store.begin(project).await?;
    let ended = store
        .finish(&mut work, (project, run), finish)
        .await?
        .ok_or(FinishError::NotRunning)?;
    tell(sessions, &mut work, project, &ended).await?;
    work.commit().await?;
    recorder.record_finished(project, run, outcome).await?;
    Ok(())
}

/// Tells the session that started `ended`, if one did, as part of `work`.
async fn tell(
    sessions: &dyn Sessions,
    work: &mut Work,
    project: &ProjectId,
    ended: &Ended,
) -> Result<(), StoreError> {
    match &ended.session {
        Some((session, step)) => sessions.run_ended(work, project, (session, step)).await,
        None => Ok(()),
    }
}

pub async fn read_tool_call(
    store: &impl RunStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<ToolCallView>, StoreError> {
    store.read(project, run).await
}

/// The tool of `run`, only while it is running.
pub async fn running_tool(
    store: &impl RunStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<ToolName>, StoreError> {
    store.running_tool(project, run).await
}

/// The tool of `run` and whether it ended, if it exists.
pub async fn call_of(
    store: &impl RunStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<RunCall>, StoreError> {
    store.call_of(project, run).await
}

/// Fails every run of one of `tools` that waits or is queued, because what it depended on was
/// revoked; `reason` is its output. Each session that started one is told in the same
/// transaction. Running runs are left to end, their calls refused.
pub async fn fail(
    (store, sessions): (&impl RunStore, &dyn Sessions),
    project: &ProjectId,
    tools: &[ToolName],
    reason: &str,
) -> Result<Vec<RunId>, StoreError> {
    let mut work = store.begin(project).await?;
    let failed = store
        .fail_unstarted(&mut work, (project, tools), reason)
        .await?;
    for ended in &failed {
        tell(sessions, &mut work, project, ended).await?;
    }
    work.commit().await?;
    Ok(failed.into_iter().map(|ended| ended.run).collect())
}
