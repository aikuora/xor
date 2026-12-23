//! The ports of tenancy to the other modules of conductor, through their public interfaces: what an
//! operator makes is kept in the record, naming the operator.

use crate::database::{StoreError, Work};
use crate::ids::{OperatorId, ProjectId};
use crate::record::{Change, EntryKind, PgRecord, record_change};

use super::super::ports::{Made, Recorder};

impl Recorder for PgRecord {
    async fn record_made(
        &self,
        work: &mut Work,
        project: &ProjectId,
        (made, operator): (Made, &OperatorId),
    ) -> Result<(), StoreError> {
        let kind = match made {
            Made::Project => EntryKind::ProjectCreated,
            Made::DeployCredential => EntryKind::DeployCredentialIssued,
        };
        let change = Change {
            operator: Some(operator),
            ..Change::default()
        };
        record_change(self, work, project, (kind, change)).await
    }
}
