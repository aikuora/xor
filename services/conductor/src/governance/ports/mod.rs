//! What governance needs from outside: where its Grants and approvals are kept, deploys' newest
//! version, and the other modules an approval or a revocation sets in motion.

use std::future::Future;

use serde_json::Value;

use crate::database::{StoreError, Work};
use crate::ids::{ApprovalId, GrantId, PersonId, ProjectId, RevocationId, RunId};

use super::domain::{ApprovalState, Approved, Endpoint, Grant, Newest, Scope, ToolName, Use};

/// A Grant as it is kept: its id, its tool, what it allows, and the values it was approved with;
/// a fixture's Grant has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub id: GrantId,
    pub tool: ToolName,
    pub grant: Grant,
    pub values: Option<Use>,
}

/// One tool's use of one endpoint of a connector, by their names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UseOf<'a> {
    pub tool: &'a ToolName,
    pub connector: &'a str,
    pub endpoint: &'a str,
}

pub trait GovernanceStore: Sync {
    /// A work of `project`, for writes that commit with their record entry.
    fn begin(&self, project: &ProjectId) -> impl Future<Output = Result<Work, StoreError>> + Send;

    /// The Grants of `tool` that are not revoked.
    fn grants(
        &self,
        project: &ProjectId,
        tool: &ToolName,
    ) -> impl Future<Output = Result<Vec<Kept>, StoreError>> + Send;

    /// The Grant of the use that is not revoked, if any, and else the newest revoked one's id,
    /// read as part of `work`.
    fn grant_of(
        &self,
        work: &mut Work,
        use_of: UseOf<'_>,
    ) -> impl Future<Output = Result<(Option<Kept>, Option<GrantId>), StoreError>> + Send;

    /// Every endpoint a Grant of `tool` approved as a write, revoked ones included, read as part of
    /// `work`.
    fn writes(
        &self,
        work: &mut Work,
        tool: &ToolName,
    ) -> impl Future<Output = Result<Vec<Endpoint>, StoreError>> + Send;

    /// Every Grant of the project that is not revoked, in the order they were approved.
    fn live(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<Kept>, StoreError>> + Send;

    /// Writes, as part of `work`, a Grant of each of `uses`, keyed by its tool and endpoint, with
    /// its values, as `person` approved them in `approved`, in place of the Grant of the same use.
    fn approve(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        approved: &Approved,
        uses: &[Use],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Marks, as part of `work`, the Grant `grant` revoked by `person`, if it was not, holding its
    /// connector's calls alone until the work ends; the Grant as it was.
    fn revoke(
        &self,
        work: &mut Work,
        project: &ProjectId,
        grant: &GrantId,
        person: &PersonId,
    ) -> impl Future<Output = Result<Option<Kept>, StoreError>> + Send;

    /// The revoked Grant `grant`, if it is one.
    fn revoked(
        &self,
        project: &ProjectId,
        grant: &GrantId,
    ) -> impl Future<Output = Result<Option<Kept>, StoreError>> + Send;

    /// Opens a pending approval of `effect` for `run`.
    fn open_approval(
        &self,
        project: &ProjectId,
        run: &RunId,
        effect: &Value,
    ) -> impl Future<Output = Result<ApprovalId, StoreError>> + Send;

    /// The approval opened for `run`, if one was.
    fn approval_of_run(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<ApprovalId>, StoreError>> + Send;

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

/// Deploys' answer on the project's newest kept version.
pub trait Versions: Sync {
    fn newest(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<Newest>, StoreError>> + Send;

    /// The project's newest kept version, read as part of `work`.
    fn newest_in(
        &self,
        work: &mut Work,
    ) -> impl Future<Output = Result<Option<Newest>, StoreError>> + Send;
}

/// The runs an approval or a revocation moves.
pub trait RunQueue: Sync {
    /// Queues an approved run, so it can be handed out.
    fn queue(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Fails every waiting or queued run of one of `tools`, with `reason` as its output; their ids.
    fn fail(
        &self,
        project: &ProjectId,
        tools: &[ToolName],
        reason: &str,
    ) -> impl Future<Output = Result<Vec<RunId>, StoreError>> + Send;
}

/// The record of what governance does, and of the calls a revocation waits on.
pub trait ApprovalRecorder: Sync {
    /// Records that an approval of a run's effect was given.
    fn record_approval(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records, as part of `work`, that `person` approved a version's changes.
    fn record_changes(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records, as part of `work`, that `person` revoked a Grant, naming the revocation.
    fn record_revocation(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        revocation: &RevocationId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records each run a revocation refused, naming it.
    fn record_refused(
        &self,
        project: &ProjectId,
        revocation: &RevocationId,
        refused: &[RunId],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Whether every call recorded through `scope` before `revocation` belongs to a run that
    /// ended, or was recorded longer ago than it may still take to arrive and is marked uncertain
    /// now.
    fn settled(
        &self,
        project: &ProjectId,
        scope: &Scope,
        revocation: &RevocationId,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}
