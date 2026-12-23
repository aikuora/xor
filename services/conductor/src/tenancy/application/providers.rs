//! Each trusted provider's client secret: a ticket and the project's key to seal it with, storing
//! the sealed bytes in `vault` once, unopened, and what signing in through a provider needs.

use protocol::{ProjectKey, Sealed};

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::super::domain::{SecretRefusal, SecretState, is_issuer};
use super::super::ports::{Claim, CredentialStore, TenancyStore};
use super::{TenancyError, owned};

/// What whoever seals a provider's client secret needs: the project's key and a ticket for that one
/// secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealing {
    pub key: ProjectKey,
    pub ticket: String,
}

/// A provider's client secret, sealed for the project's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedSecret {
    pub issuer: String,
    pub sealed: Sealed,
}

impl From<SecretRefusal> for TenancyError {
    fn from(refusal: SecretRefusal) -> Self {
        match refusal {
            SecretRefusal::Stored => Self::SecretStored,
            SecretRefusal::OtherTicket => Self::OtherTicket,
        }
    }
}

/// The provider `issuer` of `project`, held, and where its secret stands.
async fn claimed<S: TenancyStore>(
    store: &S,
    project: &ProjectId,
    issuer: &str,
) -> Result<(SecretState, S::Claim), TenancyError> {
    if !is_issuer(issuer) {
        let shown: String = issuer.chars().take(80).collect();
        return Err(TenancyError::Invalid(format!(
            "`{shown}` is not an https:// issuer"
        )));
    }
    store
        .claim(project, issuer)
        .await?
        .ok_or(TenancyError::Untrusted)
}

/// A fresh ticket to seal the client secret of `project`'s provider `issuer`, with the project's
/// key, for the operator who made the project, while that secret is not stored.
pub async fn sealing(
    store: &impl TenancyStore,
    vault: &impl CredentialStore,
    secret: &str,
    project: &ProjectId,
    issuer: &str,
) -> Result<Sealing, TenancyError> {
    owned(store, secret, project).await?;
    let (state, claim) = claimed(store, project, issuer).await?;
    state.sealable()?;
    let ticket = claim.issue_ticket().await?;
    let key = vault.project_key(project).await?;
    Ok(Sealing { key, ticket })
}

/// Stores the sealed client secret of one of `project`'s providers in `vault`, unopened, for the
/// operator who made the project: only while that provider has none stored, and only with the
/// ticket issued for it, which it spends whatever `vault` answers.
pub async fn store_client_secret(
    store: &impl TenancyStore,
    vault: &impl CredentialStore,
    secret: &str,
    project: &ProjectId,
    sealed: &SealedSecret,
) -> Result<(), TenancyError> {
    owned(store, secret, project).await?;
    let (state, claim) = claimed(store, project, &sealed.issuer).await?;
    state.accepts(&sealed.sealed.ticket)?;
    let stored = vault
        .store_client_secret(project, &sealed.issuer, &sealed.sealed)
        .await;
    claim.settle(stored.is_ok()).await?;
    Ok(stored?)
}

/// Why no one signs in through a provider.
#[derive(Debug, thiserror::Error)]
pub enum SignInRefusal {
    #[error("the project does not trust `{0}`")]
    Untrusted(String),
    #[error("no one signs in through `{0}`: its client secret is not stored")]
    NotStored(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The platform's client id at the provider `issuer` a project admin of `project` signs in through:
/// for a team project, the engine's at the team issuer, which it alone is; for any other, the
/// platform's at one of the project's own providers, refused, named, while its client secret is not
/// stored.
pub async fn sign_in_client(
    store: &impl TenancyStore,
    project: &ProjectId,
    issuer: &str,
) -> Result<String, SignInRefusal> {
    if store.is_team(project).await? {
        return store
            .team_issuer()
            .filter(|team| team.issuer == issuer)
            .map(|team| team.client_id.clone())
            .ok_or_else(|| SignInRefusal::Untrusted(issuer.to_owned()));
    }
    let client = store
        .client(project, issuer)
        .await?
        .ok_or_else(|| SignInRefusal::Untrusted(issuer.to_owned()))?;
    client
        .for_sign_in()
        .map(str::to_owned)
        .ok_or_else(|| SignInRefusal::NotStored(issuer.to_owned()))
}
