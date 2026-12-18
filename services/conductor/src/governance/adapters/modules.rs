//! Governance's ports to the other modules of conductor, through their public interfaces: runs,
//! the record and deploys' newest version. Recording a revocation and judging its calls need both
//! the record and runs, so that port is served by the platform's stores together.

use crate::database::StoreError;
use crate::deploys::{PgDeploys, newest_uses};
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
        project: &ProjectId,
        person: &PersonId,
    ) -> Result<(), StoreError> {
        record_act(
            &self.record,
            project,
            EntryKind::ChangesApproved,
            person,
            None,
        )
        .await
    }

    async fn record_revocation(
        &self,
        project: &ProjectId,
        person: &PersonId,
        revocation: &RevocationId,
        refused: &[RunId],
    ) -> Result<(), StoreError> {
        let kind = EntryKind::GrantRevoked;
        record_act(&self.record, project, kind, person, Some(revocation)).await?;
        record_failed_runs(&self.record, project, revocation, refused).await
    }

    async fn settled(&self, project: &ProjectId, scope: &Scope) -> Result<bool, StoreError> {
        settled(&self.record, &self.runs, project, scope).await
    }
}
