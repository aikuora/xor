//! Declared model providers' keys: entered and revoked as a connector's credential is, one live per
//! provider's name, and live for a call only for the kind it was entered for.

use protocol::{ModelProvider, Sealed};

use crate::database::{StoreError, Work};
use crate::ids::{CredentialId, PersonId, ProjectId, RevocationId};

use super::super::domain::{CredentialState, Purpose};
use super::super::ports::{CredentialsStore, Deployed, Entered, Revocations, Sealer};
use super::{EntryRefusal, delete, revoked};

/// Enters `sealed` as `provider`'s key, as `person`, as a connector's credential is entered: `vault`
/// stores it unopened, in place of any key under the provider's name, and only then is it recorded
/// live, with the record of its entry. A live key of the name and another kind, entered before the
/// version changed the provider's kind, is revoked in the same work and recorded so, `vault`'s
/// replacing its bytes counting as their deletion. Sealed bytes that name another kind, or none,
/// are refused before `vault` is asked.
pub async fn enter_model(
    (store, vault, record): (&impl CredentialsStore, &impl Sealer, &impl Revocations),
    acting: (&ProjectId, &PersonId),
    provider: &ModelProvider,
    sealed: &Sealed,
) -> Result<CredentialId, EntryRefusal> {
    if sealed.kind != Some(provider.kind) {
        return Err(EntryRefusal::OtherKind);
    }
    let project = acting.0;
    let keyed = (Purpose::Model, provider.name.as_str());
    let mut work = store.hold(project, keyed).await?;
    vault.store(project, keyed, sealed).await?;
    let (entered, replaced) = store.enter_model(&mut work, acting, provider).await?;
    if let Some(replaced) = replaced {
        let revocation = RevocationId::from(replaced);
        record
            .record_revoked(&mut work, acting, &revocation)
            .await?;
    }
    record.record_entered(&mut work, acting).await?;
    work.commit().await?;
    Ok(entered)
}

/// Revokes the live key of the provider `name`, whatever kind it was entered for, as `person`: from
/// now on no model call through it is recorded, and `vault` is asked to delete it. The key is
/// marked and the revocation recorded together while the provider's calls are held alone, so each
/// model call is recorded wholly before the revocation, and counted by it, or after, and refused.
pub async fn revoke_model(
    ports: (&impl CredentialsStore, &impl Sealer, &impl Revocations),
    acting: (&ProjectId, &PersonId),
    name: &str,
) -> Result<RevocationId, EntryRefusal> {
    let keyed = (Purpose::Model, name);
    let (credential, revocation) = revoked(ports, acting, keyed).await?;
    let (store, vault, _) = ports;
    delete(store, vault, acting.0, (&credential, keyed)).await?;
    Ok(revocation)
}

/// Where `provider`'s key stands for its name and kind: live, revoked with none entered since, or
/// never entered for that kind. A key entered under the name for another kind never counts, since
/// it does not open for this one.
pub async fn model_key(
    store: &impl CredentialsStore,
    project: &ProjectId,
    provider: &ModelProvider,
) -> Result<CredentialState, StoreError> {
    Ok(store
        .model_key(project, provider)
        .await?
        .map_or(CredentialState::None, |entered| entered.state))
}

/// Where `provider`'s key stands for a model call, read as part of `work`.
pub async fn model_key_standing(
    store: &impl CredentialsStore,
    work: &mut Work,
    provider: &ModelProvider,
) -> Result<crate::governance::Standing, StoreError> {
    Ok(store.model_state(work, provider).await?.standing())
}

/// Each model provider the newest version declares, with the newest key entered for its name and
/// kind, if any.
pub async fn model_providers(
    store: &impl CredentialsStore,
    deployed: &impl Deployed,
    project: &ProjectId,
) -> Result<Vec<(ModelProvider, Option<Entered>)>, StoreError> {
    let mut found = Vec::new();
    for provider in deployed.providers(project).await? {
        let entered = store.model_key(project, &provider).await?;
        found.push((provider, entered));
    }
    Ok(found)
}
