//! Credentials' ports to the other modules of conductor, through their public interfaces: `vault`,
//! deploys' newest version, and runs and the record, which a revocation moves together, so that
//! port is served by the platform's stores.

use protocol::{Purpose, Sealed};

use crate::database::{StoreError, Work};
use crate::deploys::{PgDeploys, newest_uses};
use crate::governance::Scope;
use crate::ids::{PersonId, ProjectId, RevocationId, RunId};
use crate::platform::Platform;
use crate::record::{EntryKind, record_act, record_failed_runs, settled};
use crate::runs::fail;
use crate::vault::{VaultApi, VaultError};

use super::super::domain::REVOKED;
use super::super::ports::{Connectors, Revocations, Sealer};

impl Sealer for VaultApi {
    async fn store(
        &self,
        project: &ProjectId,
        connector: &str,
        sealed: &Sealed,
    ) -> Result<(), VaultError> {
        VaultApi::store(self, project, (Purpose::Connector, connector), sealed).await
    }

    async fn delete(&self, project: &ProjectId, connector: &str) -> Result<(), VaultError> {
        VaultApi::delete(self, project, (Purpose::Connector, connector)).await
    }
}

impl Connectors for PgDeploys {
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
        let failed = fail(&self.runs, project, &scope(connector), REVOKED).await?;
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
}
