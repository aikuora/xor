//! What governance needs from outside: where its Grants and approvals are kept, deploys' newest
//! version, the trees an approval is shown in, and the other modules an approval or a revocation
//! sets in motion; and, in `reviews`, what the review setting needs.

mod reviews;

use std::future::Future;

use serde_json::Value;

use crate::database::{StoreError, Work};
use crate::identity::{ActingError, Caller};
use crate::ids::{
    AgentSessionId, ApprovalId, GrantId, PersonId, ProjectId, RevocationId, RunId, StepId,
    VersionId,
};
use crate::trees::{InterfaceTree, Shown};

use super::domain::{
    Approval, ApprovalLifetime, ApprovalState, Approved, Grant, Newest, NotApproved, Scope,
    ToolName, Use,
};

pub use reviews::{Admins, ReviewRecorder, ReviewStore, Setting};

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

    /// Opens, as part of `work`, a pending approval of `effect` for the step `step` of `run`,
    /// answered by `person` within `lifetime`.
    fn open_approval(
        &self,
        work: &mut Work,
        project: &ProjectId,
        of: (&RunId, &StepId),
        asked: (Option<&PersonId>, ApprovalLifetime, &Value),
    ) -> impl Future<Output = Result<ApprovalId, StoreError>> + Send;

    /// The approval, if it exists, read as part of `work`; `hold` holds its row until the work
    /// ends.
    fn approval(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
        hold: bool,
    ) -> impl Future<Output = Result<Option<Approval>, StoreError>> + Send;

    /// Moves a pending approval to `state`, as part of `work`, with who answered it and with which
    /// node of which version of its tree; false when it was no longer pending.
    fn mark(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
        marked: (ApprovalState, Option<(&PersonId, u32, &str)>),
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// The pending approvals past their lifetime, read as part of `work`.
    fn due(
        &self,
        work: &mut Work,
    ) -> impl Future<Output = Result<Vec<ApprovalId>, StoreError>> + Send;

    /// Cancels, as part of `work`, the pending approvals of `runs`.
    fn cancel(
        &self,
        work: &mut Work,
        runs: &[RunId],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The projects with an approval pending, across every project.
    fn projects_with_approvals(
        &self,
    ) -> impl Future<Output = Result<Vec<ProjectId>, StoreError>> + Send;
}

/// The trees an approval is shown in.
pub trait Trees: Sync {
    /// Builds and keeps, as part of `work`, the first tree of `approval`, which `shown` says, in
    /// `session` when a session shows it.
    fn show(
        &self,
        work: &mut Work,
        shown_in: (&ProjectId, &ApprovalId, Option<&AgentSessionId>),
        shown: Shown,
    ) -> impl Future<Output = Result<InterfaceTree, StoreError>> + Send;

    /// The newest tree shown for `approval`, read as part of `work`.
    fn newest(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
    ) -> impl Future<Output = Result<Option<InterfaceTree>, StoreError>> + Send;
}

/// An approval's answer, or its expiry, as the record keeps it: its run and step, where it ended,
/// the person who asked, and who answered with which node of which version of its tree.
pub struct Answer<'a> {
    pub run: &'a RunId,
    pub step: Option<&'a StepId>,
    pub state: ApprovalState,
    pub asked: Option<&'a PersonId>,
    pub answered: Option<(&'a PersonId, u32, &'a str)>,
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

    /// The description the newest kept version's builder wrote for `tool`, read as part of
    /// `work`; `None` when no kept version declares it.
    fn description_in(
        &self,
        work: &mut Work,
        tool: &ToolName,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;
}

/// The runs an approval or a revocation moves.
pub trait RunQueue: Sync {
    /// The person `run` acts for, the only one who answers its approval, read as part of `work`,
    /// which holds the run's row until it ends.
    fn asker(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<PersonId>, StoreError>> + Send;

    /// Lets the approved step `step` of `run` leave, as part of `work`, and queues the run if its
    /// attempt already ended waiting for it; an approval opened before steps queues its run.
    fn allow(
        &self,
        work: &mut Work,
        approved: (&RunId, Option<&StepId>),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Ends, as part of `work`, the run whose step `step` was not approved, as `ended` says: the
    /// step ends so, and the run too once its attempt reported that it waits, its session told and
    /// its end recorded.
    fn end(
        &self,
        work: &mut Work,
        project: &ProjectId,
        unapproved: (&RunId, Option<&StepId>),
        ended: NotApproved,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Fails every waiting or queued run of one of `tools`, with `reason` as its output, and
    /// cancels their pending approvals; their ids.
    fn fail(
        &self,
        project: &ProjectId,
        tools: &[ToolName],
        reason: &str,
    ) -> impl Future<Output = Result<Vec<RunId>, StoreError>> + Send;
}

/// The record of what governance does, and of the calls a revocation waits on.
pub trait ApprovalRecorder: Sync {
    /// Records, as part of `work`, that an approval of a run's step opened, how it was answered, or
    /// that it expired: the person who asked, and who answered with which node of which tree's
    /// version. An approval cancelled records nothing here.
    fn record_answer(
        &self,
        work: &mut Work,
        project: &ProjectId,
        answered: Answer<'_>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records that `caller`'s read or answer of an approval was refused for `reason`, once their
    /// platform token still counts, unless they had as many refusals recorded as the record keeps
    /// per person within its period.
    fn record_refused_answer(
        &self,
        caller: &impl Caller,
        reason: &str,
    ) -> impl Future<Output = Result<(), ActingError>> + Send;

    /// Records, as part of `work`, that `person` approved the changes of `version`.
    fn record_changes(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        version: &VersionId,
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
