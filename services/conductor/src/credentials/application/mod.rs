//! Credentials' use cases: entering a connector's credential, revoking it, following its
//! revocation until `vault` deleted it and every call through it is done with, and where each
//! connector's credential stands.

use protocol::Sealed;

use crate::database::StoreError;
use crate::governance::{Scope, Standing};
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

/// The calls a connector's credential allowed: every call through the connector.
fn scope(connector: &str) -> Scope {
    Scope {
        connector: connector.to_owned(),
        use_of: None,
    }
}

/// Enters `sealed` as `connector`'s credential, as `person`: `vault` stores it unopened, spending
/// its ticket, and only then is it recorded live.
pub async fn enter(
    (store, vault, record): (&impl CredentialsStore, &impl Sealer, &impl Revocations),
    (project, person): (&ProjectId, &PersonId),
    connector: &str,
    sealed: &Sealed,
) -> Result<CredentialId, EntryRefusal> {
    vault.store(project, connector, sealed).await?;
    let entered = store.enter(project, connector, person).await?;
    record.record_entered(project, person).await?;
    Ok(entered)
}

/// Revokes `connector`'s live credential, as `person`: from now on no call through it is recorded,
/// the runs waiting or queued on it fail, and `vault` is asked to delete it.
pub async fn revoke(
    (store, vault, record): (&impl CredentialsStore, &impl Sealer, &impl Revocations),
    (project, person): (&ProjectId, &PersonId),
    connector: &str,
) -> Result<RevocationId, EntryRefusal> {
    let credential = store
        .revoke(project, connector, person)
        .await?
        .ok_or(EntryRefusal::NoCredential)?;
    let revocation = RevocationId::from(credential.clone());
    record
        .revoked((project, person), &revocation, &scope(connector))
        .await?;
    delete(store, vault, project, (&credential, connector)).await?;
    Ok(revocation)
}

/// Has `vault` delete a revoked credential, and keeps that it did. A credential entered for the
/// same connector since took its place in `vault`, so the revoked one is gone already; one `vault`
/// cannot delete now stays pending.
async fn delete(
    store: &impl CredentialsStore,
    vault: &impl Sealer,
    project: &ProjectId,
    (credential, connector): (&CredentialId, &str),
) -> Result<(), StoreError> {
    let replaced = matches!(
        store.state(project, connector).await?,
        CredentialState::Live(_)
    );
    if replaced || vault.delete(project, connector).await.is_ok() {
        store.deleted(project, credential).await?;
    }
    Ok(())
}

/// Whether the revocation of `credential` is confirmed: `vault` deleted it, asked again while it
/// has not, and every call recorded through it is done with. `None` when it is no revoked
/// credential.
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
    Ok(Some(
        deleted && record.settled(project, &scope(&revoked.connector)).await?,
    ))
}

/// Where `connector`'s credential stands for a call.
pub async fn standing(
    store: &impl CredentialsStore,
    project: &ProjectId,
    connector: &str,
) -> Result<Standing, StoreError> {
    Ok(store.state(project, connector).await?.standing())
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
