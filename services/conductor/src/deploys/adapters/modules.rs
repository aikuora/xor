//! The ports of deploys to the other modules of conductor, through their public interfaces.

use crate::credentials::{CredentialState, PgCredentials, model_key};
use crate::database::{StoreError, Work};
use crate::governance::{PgGovernance, Use, approved};
use crate::ids::{ProjectId, VersionId};
use crate::record::{Change, EntryKind, PgRecord, record_change};
use crate::tenancy::{PgTenancy, deploy_allowed, project_admins};

use super::super::domain::ProviderKind;
use super::super::ports::{Approvals, DeployAccess, Happened, ModelKeys, Recorder};

impl Recorder for PgRecord {
    async fn record_version(
        &self,
        work: &mut Work,
        project: &ProjectId,
        (happened, version): (Happened, &VersionId),
    ) -> Result<(), StoreError> {
        let (kind, outcome) = match happened {
            Happened::Deployed => (EntryKind::VersionDeployed, None),
            Happened::Built => (EntryKind::VersionBuilt, None),
            Happened::Refused(code) => (EntryKind::VersionRefused, Some(code.as_str())),
        };
        let change = Change {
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

impl DeployAccess for PgTenancy {
    async fn allowed(&self, project: &ProjectId, secret: &str) -> Result<bool, StoreError> {
        deploy_allowed(self, project, secret).await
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
