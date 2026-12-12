//! Governance's use cases: deciding a tool call from its Grant, and approving its exact effect.

use serde_json::Value;

use crate::database::StoreError;
use crate::ids::{ApprovalId, ProjectId, RunId};

use super::domain::{Grant, ToolName};
use super::ports::{ApprovalRecorder, GovernanceStore, RunQueue};

#[derive(Debug, thiserror::Error)]
pub enum DecideError {
    #[error("the project has no Grant for this tool")]
    NoGrant,
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, thiserror::Error)]
pub enum ApproveError {
    #[error("no such approval")]
    NotFound,
    #[error("the approval was already answered")]
    AlreadyAnswered,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The Grant that decides whether `tool` may be called, and whether it waits for approval.
pub async fn decide(
    store: &impl GovernanceStore,
    project: &ProjectId,
    tool: &ToolName,
) -> Result<Grant, DecideError> {
    store
        .grant(project, tool)
        .await?
        .ok_or(DecideError::NoGrant)
}

/// Opens the approval of `effect`, the exact tool and input `run` would run with.
pub async fn open_approval(
    store: &impl GovernanceStore,
    project: &ProjectId,
    run: &RunId,
    effect: &Value,
) -> Result<ApprovalId, StoreError> {
    store.open_approval(project, run, effect).await
}

/// Approves a pending approval, records it, and queues its run. If queueing fails after the
/// approval, the run stays waiting and nothing is handed out or sent.
pub async fn approve(
    store: &impl GovernanceStore,
    recorder: &impl ApprovalRecorder,
    queue: &impl RunQueue,
    project: &ProjectId,
    approval: &ApprovalId,
) -> Result<(), ApproveError> {
    let (run, state) = store
        .approval(project, approval)
        .await?
        .ok_or(ApproveError::NotFound)?;
    state.approve().map_err(|_| ApproveError::AlreadyAnswered)?;
    if !store.mark_approved(project, approval).await? {
        return Err(ApproveError::AlreadyAnswered);
    }
    recorder.record_approval(project, &run).await?;
    queue.queue(project, &run).await?;
    Ok(())
}
