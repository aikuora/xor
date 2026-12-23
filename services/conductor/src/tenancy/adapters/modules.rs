//! The ports of tenancy to the other modules of conductor, through their public interfaces: what an
//! operator makes is kept in the record, naming the operator and, for a deploy credential, the
//! person it deploys for, whom identity finds or adds.

use crate::database::{StoreError, Work};
use crate::identity::{PgIdentity, find_person};
use crate::ids::{OperatorId, PersonId, ProjectId};
use crate::record::{Change, EntryKind, PgRecord, record_change};

use super::super::ports::{Made, People, Recorder};

impl Recorder for PgRecord {
    async fn record_made(
        &self,
        work: &mut Work,
        project: &ProjectId,
        (made, operator): (Made<'_>, &OperatorId),
    ) -> Result<(), StoreError> {
        let (kind, person) = match made {
            Made::Project => (EntryKind::ProjectCreated, None),
            Made::DeployCredential(person) => (EntryKind::DeployCredentialIssued, person),
        };
        let change = Change {
            person,
            operator: Some(operator),
            ..Change::default()
        };
        record_change(self, work, project, (kind, change)).await
    }
}

impl People for PgIdentity {
    async fn person(
        &self,
        work: &mut Work,
        project: &ProjectId,
        person: (&str, &str),
    ) -> Result<PersonId, StoreError> {
        find_person(self, work, project, person).await
    }
}
