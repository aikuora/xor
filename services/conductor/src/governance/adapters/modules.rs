//! Governance's ports to the other modules of conductor, through their public interfaces: runs,
//! the record and deploys' newest version. Recording a revocation and judging its calls need both
//! the record and runs, so that port is served by the platform's stores together.

use crate::database::{StoreError, Work};
use crate::deploys::{PgDeploys, newest_uses, newest_uses_in};
use crate::ids::{PersonId, ProjectId, RevocationId, RunId};
use crate::platform::Platform;
use crate::record::{EntryKind, record_act, record_event, record_failed_runs, settled};
use crate::runs::{PgRuns, fail, queue};

use super::super::domain::{Newest, Scope};
use super::super::ports::{ApprovalRecorder, RunQueue, Versions};

impl RunQueue for PgRuns {
    async fn queue(&self, project: &ProjectId, run: &RunId) -> Result<(), StoreError> {
        queue(self, project, run).await
    }

    async fn fail(
        &self,
        project: &ProjectId,
        scope: &Scope,
        reason: &str,
    ) -> Result<Vec<RunId>, StoreError> {
        fail(self, project, scope, reason).await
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
