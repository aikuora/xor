//! Credentials' use cases: entering a connector's credential, revoking it, following its
//! revocation until `vault` deleted it and every call through it is done with, and where each
//! connector's credential stands.

use protocol::{ProviderKind, Sealed};

use crate::database::{StoreError, Work};
use crate::governance::Standing;
use crate::ids::{CredentialId, PersonId, ProjectId, RevocationId};
use crate::vault::VaultError;

use super::domain::CredentialState;
use super::ports::{Connectors, CredentialsStore, Entered, Revocations, Sealer};

/// Why a credential was not entered or revoked.
#[derive(Debug, thiserror::Error)]
pub enum EntryRefusal {
    #[error("the connector has no live credential")]
    NoCredential,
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
    let mut work = store.hold(project, connector).await?;
    vault.store(project, connector, sealed).await?;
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
    (store, vault, record): (&impl CredentialsStore, &impl Sealer, &impl Revocations),
    acting: (&ProjectId, &PersonId),
    connector: &str,
) -> Result<RevocationId, EntryRefusal> {
    let project = acting.0;
    let mut work = store.hold(project, connector).await?;
    let credential = store
        .revoke(&mut work, acting, connector)
        .await?
        .ok_or(EntryRefusal::NoCredential)?;
    let revocation = RevocationId::from(credential.clone());
    record
        .record_revoked(&mut work, acting, &revocation)
        .await?;
    work.commit().await?;
    record.fail(project, &revocation, connector).await?;
    delete(store, vault, project, (&credential, connector)).await?;
    Ok(revocation)
}

/// Has `vault` delete a revoked credential, and keeps that it did. A credential entered for the
/// same connector since took its place in `vault`, so the revoked one is gone already; one `vault`
/// cannot delete now stays pending. The connector is held alone meanwhile, so an entry either
/// recorded its credential live before, or stores it in `vault` only after this delete.
async fn delete(
    store: &impl CredentialsStore,
    vault: &impl Sealer,
    project: &ProjectId,
    (credential, connector): (&CredentialId, &str),
) -> Result<(), StoreError> {
    let mut work = store.hold(project, connector).await?;
    let replaced = matches!(
        store.state(&mut work, connector).await?,
        CredentialState::Live(_)
    );
    if replaced || vault.delete(project, connector).await.is_ok() {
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
        delete(store, vault, project, (credential, &revoked.connector)).await?;
        store
            .revoked(project, credential)
            .await?
            .is_some_and(|now| now.deleted)
    };
    let revocation = RevocationId::from(credential.clone());
    Ok(Some(
        deleted
            && record
                .settled(project, &revoked.connector, &revocation)
                .await?,
    ))
}

/// Where `connector`'s credential stands for a call, read as part of `work`.
pub async fn standing(
    store: &impl CredentialsStore,
    work: &mut Work,
    connector: &str,
) -> Result<Standing, StoreError> {
    Ok(store.state(work, connector).await?.standing())
}

/// Whether a key is live for the declared model provider `name` of `kind`: one entered under that
/// name for another kind never counts, since it does not open for this one.
pub async fn model_key_live(
    store: &impl CredentialsStore,
    project: &ProjectId,
    (name, kind): (&str, ProviderKind),
) -> Result<bool, StoreError> {
    store.model_key_live(project, name, kind).await
}

/// Each connector the newest version calls, and each one a credential was entered for, with where
/// its credential stands.
pub async fn connectors(
    store: &impl CredentialsStore,
    deployed: &impl Connectors,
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
