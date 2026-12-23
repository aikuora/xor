//! Governance's ports to the other modules of conductor, through their public interfaces: runs,
//! the record, the trees an approval is shown in, and deploys' newest version. Recording a
//! revocation and judging its calls need both the record and runs, and a run's end tells the
//! sessions and is recorded, so those ports are served by the platform's stores together.

use crate::database::{StoreError, Work};
use crate::deploys::{PgDeploys, newest_description_in, newest_uses, newest_uses_in};
use crate::identity::{ActingError, Caller};
use crate::ids::{
    AgentSessionId, ApprovalId, PersonId, ProjectId, RevocationId, RunId, StepId, VersionId,
};
use crate::platform::Platform;
use crate::record::{
    Answered, Change, EntryKind, record_act, record_answer, record_caller_refused, record_change,
    record_event_in, record_failed_runs, settled,
};
use crate::runs::{RunState, allow_step, end_step, fail, hold_person};
use crate::trees::{InterfaceTree, PgTrees, Shown, newest_tree, show_tree};

use super::super::domain::{ApprovalState, Newest, NotApproved, Scope, ToolName};
use super::super::ports::{Answer, ApprovalRecorder, RunQueue, Trees, Versions};

impl RunQueue for Platform {
    async fn asker(&self, work: &mut Work, run: &RunId) -> Result<Option<PersonId>, StoreError> {
        hold_person(&self.runs, work, run).await
    }

    async fn allow(
        &self,
        work: &mut Work,
        approved: (&RunId, Option<&StepId>),
    ) -> Result<(), StoreError> {
        allow_step(&self.runs, work, approved).await
    }

    async fn end(
        &self,
        work: &mut Work,
        project: &ProjectId,
        unapproved: (&RunId, Option<&StepId>),
        ended: NotApproved,
    ) -> Result<(), StoreError> {
        let state = match ended {
            NotApproved::Rejected => RunState::Rejected,
            NotApproved::Expired => RunState::Expired,
        };
        let stores = (&self.runs, self.sessions.as_ref());
        if end_step(stores, work, project, unapproved, state).await? {
            let finished = (unapproved.0, EntryKind::RunFinished);
            record_event_in(&self.record, work, project, finished, Some(state.as_str())).await?;
        }
        Ok(())
    }

    async fn fail(
        &self,
        project: &ProjectId,
        tools: &[ToolName],
        reason: &str,
    ) -> Result<Vec<RunId>, StoreError> {
        let stores = (&self.runs, self.sessions.as_ref(), self);
        fail(stores, project, tools, reason).await
    }
}

impl Trees for PgTrees {
    async fn show(
        &self,
        work: &mut Work,
        shown_in: (&ProjectId, &ApprovalId, Option<&AgentSessionId>),
        shown: Shown,
    ) -> Result<InterfaceTree, StoreError> {
        show_tree(self, work, shown_in, shown).await
    }

    async fn newest(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
    ) -> Result<Option<InterfaceTree>, StoreError> {
        newest_tree(self, work, approval).await
    }
}

impl Versions for PgDeploys {
    async fn newest(&self, project: &ProjectId) -> Result<Option<Newest>, StoreError> {
        newest_uses(self, project).await
    }

    async fn newest_in(&self, work: &mut Work) -> Result<Option<Newest>, StoreError> {
        newest_uses_in(self, work).await
    }

    async fn description_in(
        &self,
        work: &mut Work,
        tool: &ToolName,
    ) -> Result<Option<String>, StoreError> {
        newest_description_in(self, work, tool.as_str()).await
    }
}

impl ApprovalRecorder for Platform {
    async fn record_answer(
        &self,
        work: &mut Work,
        project: &ProjectId,
        answer: Answer<'_>,
    ) -> Result<(), StoreError> {
        let Some(kind) = answer_kind(answer.state) else {
            return Ok(());
        };
        let answered = Answered {
            run: answer.run,
            step: answer.step,
            asked: answer.asked,
            by: answer.answered,
            approved: answer.state == ApprovalState::Approved,
        };
        record_answer(&self.record, work, project, (kind, answered)).await
    }

    async fn record_refused_answer(
        &self,
        caller: &impl Caller,
        reason: &str,
    ) -> Result<(), ActingError> {
        let refused = (EntryKind::ApprovalRefused, reason);
        record_caller_refused(&self.record, caller, refused).await
    }

    async fn record_changes(
        &self,
        work: &mut Work,
        (project, person): (&ProjectId, &PersonId),
        version: &VersionId,
    ) -> Result<(), StoreError> {
        let approved = Change {
            person: Some(person),
            version: Some(version),
            ..Change::default()
        };
        let change = (EntryKind::ChangesApproved, approved);
        record_change(&self.record, work, project, change).await
    }

    async fn record_revocation(
        &self,
        work: &mut Work,
        (project, person): (&ProjectId, &PersonId),
        revocation: &RevocationId,
    ) -> Result<(), StoreError> {
        let act = (EntryKind::GrantRevoked, person);
        record_act(&self.record, work, project, act, Some(revocation)).await
    }

    async fn record_refused(
        &self,
        project: &ProjectId,
        revocation: &RevocationId,
        refused: &[RunId],
    ) -> Result<(), StoreError> {
        record_failed_runs(&self.record, project, revocation, refused).await
    }

    async fn settled(
        &self,
        project: &ProjectId,
        scope: &Scope,
        revocation: &RevocationId,
    ) -> Result<bool, StoreError> {
        settled(&self.record, &self.runs, project, (scope, revocation)).await
    }
}

/// The kind of entry an approval left in `state` is recorded as: none for one cancelled, whose run
/// the revocation that cancelled it records failed.
fn answer_kind(state: ApprovalState) -> Option<EntryKind> {
    match state {
        ApprovalState::Pending => Some(EntryKind::ApprovalPending),
        ApprovalState::Approved => Some(EntryKind::ApprovalApproved),
        ApprovalState::Rejected => Some(EntryKind::ApprovalRejected),
        ApprovalState::Expired => Some(EntryKind::ApprovalExpired),
        ApprovalState::Cancelled => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_approval_is_recorded_as_pending_approved_rejected_or_expired_and_never_when_cancelled() {
        let kinds: Vec<_> = ApprovalState::ALL.into_iter().map(answer_kind).collect();
        assert_eq!(
            kinds,
            [
                Some(EntryKind::ApprovalPending),
                Some(EntryKind::ApprovalApproved),
                Some(EntryKind::ApprovalRejected),
                Some(EntryKind::ApprovalExpired),
                None,
            ]
        );
    }
}
