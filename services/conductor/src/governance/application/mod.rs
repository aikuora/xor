//! Governance's use cases: deciding a tool call from its Grant, approving its exact effect,
//! approving a version's changes, and revoking a Grant.

mod changes;
mod revocations;

pub use changes::{
    ChangesRefusal, GrantView, approve_changes, approved, called, grants, tools_through, writes,
};
pub use revocations::{RevokeRefusal, revocation, revoke};

use serde_json::Value;

use crate::database::StoreError;
use crate::ids::{ApprovalId, ProjectId, RunId};

use super::domain::{Grant, ToolName};
use super::ports::{ApprovalRecorder, GovernanceStore, RunQueue, Versions};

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

/// The Grants that decide whether `tool` may be called, and whether it waits for approval: one
/// that applies for each endpoint the newest version says the tool uses, with exactly the values
/// it declares. A project with no version, which only a fixture has, uses what its Grants allow.
/// A tool with no Grant, or with any use no Grant allows, is not called.
pub async fn decide(
    store: &impl GovernanceStore,
    versions: &impl Versions,
    project: &ProjectId,
    tool: &ToolName,
) -> Result<Vec<Grant>, DecideError> {
    let kept = store.grants(project, tool).await?;
    if kept.is_empty() {
        return Err(DecideError::NoGrant);
    }
    let Some(newest) = versions.newest(project).await? else {
        return Ok(kept.into_iter().map(|each| each.grant).collect());
    };
    let used: Vec<_> = newest
        .uses
        .iter()
        .filter(|each| each.tool == *tool)
        .collect();
    if used.is_empty() {
        return Err(DecideError::NoGrant);
    }
    used.into_iter()
        .map(|each| {
            kept.iter()
                .find(|grant| grant.values.as_ref() == Some(each))
                .map(|grant| grant.grant.clone())
                .ok_or(DecideError::NoGrant)
        })
        .collect()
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

/// The approval opened for `run`, if one was.
pub async fn approval_of_run(
    store: &impl GovernanceStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<ApprovalId>, StoreError> {
    store.approval_of_run(project, run).await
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
