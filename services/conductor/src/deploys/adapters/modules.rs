//! The ports of deploys to the other modules of conductor, through their public interfaces.

use crate::credentials::{CredentialState, PgCredentials, model_key};
use crate::database::{StoreError, Work};
use crate::governance::{PgGovernance, Review, Use, approved, version_review};
use crate::ids::{PersonId, ProjectId, VersionId};
use crate::record::{Change, EntryKind, PgRecord, record_change};
use crate::tenancy::{PgTenancy, deploy_credential, project_admins};

use super::super::domain::ProviderKind;
use super::super::ports::{
    Approvals, DeployAccess, Deployer, Happened, ModelKeys, Recorder, Reviews,
};

impl Recorder for PgRecord {
    async fn record_version(
        &self,
        work: &mut Work,
        project: &ProjectId,
        (happened, version): (Happened, &VersionId),
        by: Option<&PersonId>,
    ) -> Result<(), StoreError> {
        let (kind, outcome) = match happened {
            Happened::Deployed => (EntryKind::VersionDeployed, None),
            Happened::Built => (EntryKind::VersionBuilt, None),
            Happened::Refused(code) => (EntryKind::VersionRefused, Some(code.as_str())),
        };
        let change = Change {
            person: by,
            version: Some(version),
            outcome,
            ..Change::default()
        };
        record_change(self, work, project, (kind, change)).await
    }
}

impl Approvals for PgGovernance {
    async fn approved(&self, project: &ProjectId) -> Result<Vec<Use>, StoreError> {
        approved(self, project).await
    }
}

impl Reviews for PgGovernance {
    async fn review(
        &self,
        project: &ProjectId,
        version: (&VersionId, Option<&str>),
        deployed_by: Option<&PersonId>,
        waits: bool,
    ) -> Result<Review, StoreError> {
        version_review(self, project, version, deployed_by, waits).await
    }
}

impl DeployAccess for PgTenancy {
    async fn deployer(
        &self,
        project: &ProjectId,
        secret: &str,
    ) -> Result<Option<Deployer>, StoreError> {
        let found = deploy_credential(self, project, secret).await?;
        Ok(found.map(|(credential, person)| Deployer { credential, person }))
    }

    async fn project_admins(&self, project: &ProjectId) -> Result<u32, StoreError> {
        project_admins(self, project).await
    }
}

impl ModelKeys for PgCredentials {
    async fn entered(
        &self,
        project: &ProjectId,
        name: &str,
        kind: ProviderKind,
    ) -> Result<bool, StoreError> {
        let provider = protocol::ModelProvider {
            name: name.to_owned(),
            kind,
        };
        let state = model_key(self, project, &provider).await?;
        Ok(matches!(state, CredentialState::Live(_)))
    }
}
