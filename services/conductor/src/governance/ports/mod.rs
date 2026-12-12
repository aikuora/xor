//! What governance needs from outside: where its Grants and approvals are kept, and the other
//! modules an approval sets in motion.

use std::future::Future;

use serde_json::Value;

use crate::database::StoreError;
use crate::ids::{ApprovalId, ProjectId, RunId};

use super::domain::{ApprovalState, Grant, ToolName};

pub trait GovernanceStore: Sync {
    fn grant(
        &self,
        project: &ProjectId,
        tool: &ToolName,
    ) -> impl Future<Output = Result<Option<Grant>, StoreError>> + Send;

    /// Opens a pending approval of `effect` for `run`.
    fn open_approval(
        &self,
        project: &ProjectId,
        run: &RunId,
        effect: &Value,
    ) -> impl Future<Output = Result<ApprovalId, StoreError>> + Send;

    /// The approval's run and state, if it exists.
    fn approval(
        &self,
        project: &ProjectId,
        approval: &ApprovalId,
    ) -> impl Future<Output = Result<Option<(RunId, ApprovalState)>, StoreError>> + Send;

    /// Moves a pending approval to approved; false when it was no longer pending.
    fn mark_approved(
        &self,
        project: &ProjectId,
        approval: &ApprovalId,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

/// Queues an approved run, so it can be handed out.
pub trait RunQueue: Sync {
    fn queue(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// Records that an approval was given.
pub trait ApprovalRecorder: Sync {
    fn record_approval(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}
