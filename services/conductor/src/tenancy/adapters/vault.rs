//! Tenancy's credential store is `vault`, reached through conductor's client of it: a project's
//! key, and each provider's sealed client secret, stored under its issuer.

use protocol::{ProjectKey, Purpose, Sealed};

use crate::ids::ProjectId;
use crate::vault::{VaultApi, VaultError};

use super::super::ports::CredentialStore;

impl CredentialStore for VaultApi {
    async fn project_key(&self, project: &ProjectId) -> Result<ProjectKey, VaultError> {
        VaultApi::project_key(self, project).await
    }

    async fn store_client_secret(
        &self,
        project: &ProjectId,
        issuer: &str,
        sealed: &Sealed,
    ) -> Result<(), VaultError> {
        self.store(project, (Purpose::OidcClient, issuer), sealed)
            .await
    }
}
