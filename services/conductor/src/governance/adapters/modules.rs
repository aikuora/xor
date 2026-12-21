//! Governance's ports to the other modules of conductor, through their public interfaces: runs,
//! the record and deploys' newest version. Recording a revocation and judging its calls need both
//! the record and runs, and a run's end tells the sessions, so those ports are served by the
//! platform's stores together.

use crate::database::{StoreError, Work};
use crate::deploys::{PgDeploys, newest_uses, newest_uses_in};
use crate::ids::{PersonId, ProjectId, RevocationId, RunId};
use crate::platform::Platform;
use crate::record::{EntryKind, record_act, record_event, record_failed_runs, settled};
use crate::runs::{fail, queue};

use super::super::domain::{Newest, Scope, ToolName};
use super::super::ports::{ApprovalRecorder, RunQueue, Versions};

impl RunQueue for Platform {
    async fn queue(&self, project: &ProjectId, run: &RunId) -> Result<(), StoreError> {
        queue(&self.runs, project, run).await
    }

    async fn fail(
        &self,
        project: &ProjectId,
        tools: &[ToolName],
        reason: &str,
    ) -> Result<Vec<RunId>, StoreError> {
        let stores = (&self.runs, self.sessions.as_ref());
        fail(stores, project, tools, reason).await
    }
}

impl Versions for PgDeploys {
    async fn newest(&self, project: &ProjectId) -> Result<Option<Newest>, StoreError> {
        newest_uses(self, project).await
    }

    async fn newest_in(&self, work: &mut Work) -> Result<Option<Newest>, StoreError> {
        newest_uses_in(self, work).await
    }
}

impl ApprovalRecorder for Platform {
    async fn record_approval(&self, project: &ProjectId, run: &RunId) -> Result<(), StoreError> {
        record_event(
            &self.record,
            project,
            run,
            EntryKind::ApprovalApproved,
            None,
        )
        .await
    }

    async fn record_changes(
        &self,
        work: &mut Work,
        (project, person): (&ProjectId, &PersonId),
    ) -> Result<(), StoreError> {
        let act = (EntryKind::ChangesApproved, person);
        record_act(&self.record, work, project, act, None).await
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
