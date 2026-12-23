//! Credentials' ports to the other modules of conductor, through their public interfaces: `vault`,
//! deploys' newest version, and runs and the record, which an entry or a revocation moves
//! together, so that port is served by the platform's stores.

use protocol::{ModelProvider, Sealed};

use crate::database::{StoreError, Work};
use crate::deploys::{PgDeploys, newest_providers, newest_uses};
use crate::governance::{Scope, tools_through};
use crate::ids::{PersonId, ProjectId, RevocationId, RunId};
use crate::platform::Platform;
use crate::record::{EntryKind, model_calls_settled, record_act, record_failed_runs, settled};
use crate::runs::fail;
use crate::vault::{VaultApi, VaultError};

use super::super::domain::{Purpose, REVOKED};
use super::super::ports::{Deployed, Revocations, Sealer};

impl Sealer for VaultApi {
    async fn store(
        &self,
        project: &ProjectId,
        (purpose, name): (Purpose, &str),
        sealed: &Sealed,
    ) -> Result<(), VaultError> {
        VaultApi::store(self, project, (purpose.sealed(), name), sealed).await
    }

    async fn delete(
        &self,
        project: &ProjectId,
        (purpose, name): (Purpose, &str),
    ) -> Result<(), VaultError> {
        VaultApi::delete(self, project, (purpose.sealed(), name)).await
    }
}

impl Deployed for PgDeploys {
    async fn connectors(&self, project: &ProjectId) -> Result<Vec<String>, StoreError> {
        let mut names: Vec<String> = newest_uses(self, project)
            .await?
            .map_or_default(|newest| newest.uses)
            .into_iter()
            .map(|used| used.endpoint.connector)
            .collect();
        names.sort();
        names.dedup();
        Ok(names)
    }

    async fn providers(&self, project: &ProjectId) -> Result<Vec<ModelProvider>, StoreError> {
        newest_providers(self, project).await
    }
}

/// The calls a connector's credential allowed: every call through the connector.
fn scope(connector: &str) -> Scope {
    Scope {
        connector: connector.to_owned(),
        use_of: None,
    }
}

impl Revocations for Platform {
    async fn record_entered(
        &self,
        work: &mut Work,
        (project, person): (&ProjectId, &PersonId),
    ) -> Result<(), StoreError> {
        let act = (EntryKind::CredentialEntered, person);
        record_act(&self.record, work, project, act, None).await
    }

    async fn record_revoked(
        &self,
        work: &mut Work,
        (project, person): (&ProjectId, &PersonId),
        revocation: &RevocationId,
    ) -> Result<(), StoreError> {
        let act = (EntryKind::CredentialRevoked, person);
        record_act(&self.record, work, project, act, Some(revocation)).await
    }

    async fn fail(
        &self,
        project: &ProjectId,
        revocation: &RevocationId,
        connector: &str,
    ) -> Result<Vec<RunId>, StoreError> {
        let tools = tools_through(&self.governance, project, connector).await?;
        let stores = (&self.runs, self.sessions.as_ref(), self);
        let failed = fail(stores, project, &tools, REVOKED).await?;
        record_failed_runs(&self.record, project, revocation, &failed).await?;
        Ok(failed)
    }

    async fn settled(
        &self,
        project: &ProjectId,
        connector: &str,
        revocation: &RevocationId,
    ) -> Result<bool, StoreError> {
        let scope = scope(connector);
        settled(&self.record, &self.runs, project, (&scope, revocation)).await
    }

    async fn model_settled(
        &self,
        project: &ProjectId,
        provider: &ModelProvider,
        revocation: &RevocationId,
    ) -> Result<bool, StoreError> {
        model_calls_settled(
            &self.record,
            project,
            (provider, revocation),
            self.models.time(),
        )
        .await
    }
}
