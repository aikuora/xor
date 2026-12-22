//! The ports of deploys to the other modules of conductor, through their public interfaces.

use crate::credentials::{CredentialState, PgCredentials, model_key};
use crate::database::StoreError;
use crate::governance::{PgGovernance, Use, approved};
use crate::ids::ProjectId;
use crate::tenancy::{PgTenancy, deploy_allowed, project_admins};

use super::super::domain::ProviderKind;
use super::super::ports::{Approvals, DeployAccess, ModelKeys};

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
