//! Credentials' use cases: entering a connector's credential, revoking it, following a revocation
//! until `vault` deleted what it revoked and every call through it is done with, and where each
//! connector's credential stands. A model provider's key, in `models`, follows the same rules.

mod models;

pub use models::{enter_model, model_key, model_key_standing, model_providers, revoke_model};

use protocol::{ModelProvider, Sealed};

use crate::database::{StoreError, Work};
use crate::governance::Standing;
use crate::ids::{CredentialId, PersonId, ProjectId, RevocationId};
use crate::vault::VaultError;

use super::domain::{Holder, Purpose};
use super::ports::{CredentialsStore, Deployed, Entered, Revocations, Sealer};

/// Why a credential was not entered or revoked.
#[derive(Debug, thiserror::Error)]
pub enum EntryRefusal {
    #[error("the connector or model provider has no live credential")]
    NoCredential,
    #[error("the sealed key does not name its provider's kind")]
    OtherKind,
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Enters `sealed` as `connector`'s credential, as `person`: `vault` stores it unopened, spending
/// its ticket, and only then is it recorded live, with the record of its entry. The connector is
/// held alone from before `vault` stores it until then, so a revocation's delete never falls in
/// between and deletes the new credential by its name.
pub async fn enter(
    (store, vault, record): (&impl CredentialsStore, &impl Sealer, &impl Revocations),
    acting: (&ProjectId, &PersonId),
    connector: &str,
    sealed: &Sealed,
) -> Result<CredentialId, EntryRefusal> {
    let project = acting.0;
    let keyed = (Purpose::Connector, connector);
    let mut work = store.hold(project, keyed).await?;
    vault.store(project, keyed, sealed).await?;
    let entered = store.enter(&mut work, acting, connector).await?;
    record.record_entered(&mut work, acting).await?;
    work.commit().await?;
    Ok(entered)
}

/// Revokes `connector`'s live credential, as `person`: from now on no call through it is recorded,
/// the runs waiting or queued on it fail, and `vault` is asked to delete it. The credential is
/// marked and the revocation recorded together, while the connector's calls are held alone, so
/// each call is recorded wholly before the revocation, and counted by it, or after, and refused.
pub async fn revoke(
    ports: (&impl CredentialsStore, &impl Sealer, &impl Revocations),
    acting: (&ProjectId, &PersonId),
    connector: &str,
) -> Result<RevocationId, EntryRefusal> {
    let (credential, revocation) = revoked(ports, acting, (Purpose::Connector, connector)).await?;
    let (store, vault, record) = ports;
    record.fail(acting.0, &revocation, connector).await?;
    let keyed = (Purpose::Connector, connector);
    delete(store, vault, acting.0, (&credential, keyed)).await?;
    Ok(revocation)
}

/// Marks the live credential of `keyed`'s purpose and name revoked by `person` and records its
/// revocation, in one work that holds its calls alone.
async fn revoked(
    (store, _, record): (&impl CredentialsStore, &impl Sealer, &impl Revocations),
    acting: (&ProjectId, &PersonId),
    keyed: (Purpose, &str),
) -> Result<(CredentialId, RevocationId), EntryRefusal> {
    let mut work = store.hold(acting.0, keyed).await?;
    let credential = store
        .revoke(&mut work, acting, keyed)
        .await?
        .ok_or(EntryRefusal::NoCredential)?;
    let revocation = RevocationId::from(credential.clone());
    record
        .record_revoked(&mut work, acting, &revocation)
        .await?;
    work.commit().await?;
    Ok((credential, revocation))
}

/// Has `vault` delete a revoked credential, and keeps that it did. A credential entered for the
/// same purpose and name since took its place in `vault`, so the revoked one is gone already; one
/// `vault` cannot delete now stays pending. Its calls are held alone meanwhile, so an entry either
/// recorded its credential live before, or stores it in `vault` only after this delete.
async fn delete(
    store: &impl CredentialsStore,
    vault: &impl Sealer,
    project: &ProjectId,
    (credential, keyed): (&CredentialId, (Purpose, &str)),
) -> Result<(), StoreError> {
    let mut work = store.hold(project, keyed).await?;
    let replaced = store.live(&mut work, keyed).await?;
    if replaced || vault.delete(project, keyed).await.is_ok() {
        store.deleted(&mut work, credential).await?;
        work.commit().await?;
    }
    Ok(())
}

/// Whether the revocation of `credential` is confirmed: `vault` deleted it, asked again while it
/// has not, and every call recorded through it before its revocation is done with. `None` when it
/// is no revoked credential.
pub async fn revocation(
    (store, vault, record): (&impl CredentialsStore, &impl Sealer, &impl Revocations),
    project: &ProjectId,
    credential: &CredentialId,
) -> Result<Option<bool>, StoreError> {
    let Some(revoked) = store.revoked(project, credential).await? else {
        return Ok(None);
    };
    let deleted = revoked.deleted || {
        delete(store, vault, project, (credential, revoked.holder.keyed())).await?;
        store
            .revoked(project, credential)
            .await?
            .is_some_and(|now| now.deleted)
    };
    let revocation = RevocationId::from(credential.clone());
    let settled = match revoked.holder {
        Holder::Connector(connector) => record.settled(project, &connector, &revocation).await?,
        Holder::Model { name, kind } => {
            let provider = ModelProvider { name, kind };
            record
                .model_settled(project, &provider, &revocation)
                .await?
        }
    };
    Ok(Some(deleted && settled))
}

/// Where `connector`'s credential stands for a call, read as part of `work`.
pub async fn standing(
    store: &impl CredentialsStore,
    work: &mut Work,
    connector: &str,
) -> Result<Standing, StoreError> {
    Ok(store.state(work, connector).await?.standing())
}

/// Each connector the newest version calls, and each one a credential was entered for, with where
/// its credential stands.
pub async fn connectors(
    store: &impl CredentialsStore,
    deployed: &impl Deployed,
    project: &ProjectId,
) -> Result<Vec<(String, Option<Entered>)>, StoreError> {
    let mut entered = store.entered(project).await?;
    let mut found: Vec<(String, Option<Entered>)> = Vec::new();
    for name in deployed.connectors(project).await? {
        let position = entered.iter().position(|each| each.connector == name);
        found.push((name, position.map(|at| entered.remove(at))));
    }
    found.extend(
        entered
            .into_iter()
            .map(|each| (each.connector.clone(), Some(each))),
    );
    found.sort_by(|left, right| left.0.cmp(&right.0));
    found.dedup_by(|left, right| left.0 == right.0);
    Ok(found)
}
