//! Governance's ports to the other modules of conductor, through their public interfaces.

use crate::database::StoreError;
use crate::ids::{ProjectId, RunId};
use crate::record::{EntryKind, PgRecord, record_event};
use crate::runs::{PgRuns, queue};

use super::super::ports::{ApprovalRecorder, RunQueue};

impl RunQueue for PgRuns {
    async fn queue(&self, project: &ProjectId, run: &RunId) -> Result<(), StoreError> {
        queue(self, project, run).await
    }
}

impl ApprovalRecorder for PgRecord {
    async fn record_approval(&self, project: &ProjectId, run: &RunId) -> Result<(), StoreError> {
        record_event(self, project, run, EntryKind::ApprovalApproved, None).await
    }
}
