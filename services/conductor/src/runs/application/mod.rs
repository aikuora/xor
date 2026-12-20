//! The use cases of runs: asking for a tool call, queueing it once approved, handing it out,
//! finishing it, reading it, and failing the runs a revocation leaves without what they need.

use serde_json::Value;

use crate::database::StoreError;
use crate::governance::{DecideError, Endpoint, Scope, ToolName};
use crate::ids::{ApprovalId, ProjectId, RunId};

use super::domain::{Outcome, RunCall, RunState, ToolCallView, Work, exact_effect};
use super::ports::{Finish, Governor, NewRun, RunRecorder, RunStore};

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

/// Stores a run for `tool` with `input`, bound to the endpoint its Grant allows. A write waits for
/// the approval of its exact effect; nothing hands it out until then.
pub async fn request_tool_call(
    store: &impl RunStore,
    governor: &impl Governor,
    project: &ProjectId,
    tool: &ToolName,
    input: &Value,
) -> Result<Accepted, DecideError> {
    let grant = governor.decide(project, tool).await?;
    let state = RunState::first(grant.needs_approval());
    let new = NewRun {
        tool,
        input,
        endpoint: &grant.endpoint,
        state,
    };
    let run = store.create(project, new).await?;
    let approval = if state == RunState::Waiting {
        Some(
            governor
                .open_approval(project, &run, &exact_effect(tool, input))
                .await?,
        )
    } else {
        None
    };
    Ok(Accepted {
        run,
        state,
        approval,
    })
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
) -> Result<Option<Work>, StoreError> {
    store.claim(project).await
}

/// Stores how a running run ended, and records it.
pub async fn finish_run(
    store: &impl RunStore,
    recorder: &impl RunRecorder,
    project: &ProjectId,
    run: &RunId,
    finish: Finish<'_>,
) -> Result<(), FinishError> {
    let outcome: Outcome = finish.outcome;
    if !store.finish(project, run, finish).await? {
        return Err(FinishError::NotRunning);
    }
    recorder.record_finished(project, run, outcome).await?;
    Ok(())
}

pub async fn read_tool_call(
    store: &impl RunStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<ToolCallView>, StoreError> {
    store.read(project, run).await
}

/// The tool of `run` and the exact endpoint it may call, only while it is running.
pub async fn running_call(
    store: &impl RunStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<(ToolName, Endpoint)>, StoreError> {
    store.running_endpoint(project, run).await
}

/// What `run` calls and whether it ended, if it exists.
pub async fn call_of(
    store: &impl RunStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<RunCall>, StoreError> {
    store.call_of(project, run).await
}

/// Fails every run that waits or is queued and that `scope` covers, because what it depended on
/// was revoked; `reason` is its output. Running runs are left to end, their calls refused.
pub async fn fail(
    store: &impl RunStore,
    project: &ProjectId,
    scope: &Scope,
    reason: &str,
) -> Result<Vec<RunId>, StoreError> {
    store.fail_unstarted(project, scope, reason).await
}
