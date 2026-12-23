//! Tenancy's use cases: making the first operator, making a project, giving a builder an hour to
//! deploy it and checking that credential, storing each provider's client secret once, the
//! project's admins, and the apps it trusts.

mod admins;
mod apps;
mod providers;

pub use admins::{is_project_admin, open_invitation, redeem, trusted_issuers};
pub use apps::{add_app, app_added, apps, authenticated_app, remove_app};
pub use providers::{SealedSecret, SignInRefusal, sealing, sign_in_client, store_client_secret};

use crate::database::StoreError;
use crate::ids::{OperatorId, ProjectId};

use super::domain::{DEPLOY_CREDENTIAL_SECONDS, Issuers, NewProject};
use super::ports::{Created, DeployCredential, Made, Recorder, TenancyStore, VaultError};

#[derive(Debug, thiserror::Error)]
pub enum TenancyError {
    #[error("no valid operator credential")]
    Unauthorized,
    #[error("no such project")]
    NotFound,
    #[error("{0}")]
    Invalid(String),
    #[error("the project does not trust that identity provider")]
    Untrusted,
    #[error("the provider's client secret is stored, and is never replaced")]
    SecretStored,
    #[error("the ticket is not the one issued for this provider's secret, or was already used")]
    OtherTicket,
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The first operator's credential, made at first start and shown only then; `None` once it exists.
pub async fn install(store: &impl TenancyStore) -> Result<Option<String>, StoreError> {
    store.make_first_operator().await
}

async fn operator(store: &impl TenancyStore, secret: &str) -> Result<OperatorId, TenancyError> {
    store
        .operator(secret)
        .await?
        .ok_or(TenancyError::Unauthorized)
}

/// The operator whose credential `secret` is, once it made `project`; another operator's project is
/// not found.
async fn owned(
    store: &impl TenancyStore,
    secret: &str,
    project: &ProjectId,
) -> Result<OperatorId, TenancyError> {
    let operator = operator(store, secret).await?;
    if store.made_by(project, &operator).await? {
        Ok(operator)
    } else {
        Err(TenancyError::NotFound)
    }
}

/// That the operator whose credential `secret` is made `project`, as every operation route about
/// a project asks; another operator's project is not found.
pub async fn operated(
    store: &impl TenancyStore,
    secret: &str,
    project: &ProjectId,
) -> Result<(), TenancyError> {
    owned(store, secret, project).await.map(drop)
}

/// Makes a project for the operator whose credential `secret` is, trusting each provider, an
/// issuer `allowed` lets it trust and the platform's client id there, recorded with the operator
/// in the project's own transaction.
pub async fn create_project(
    (store, recorder): (&impl TenancyStore, &impl Recorder),
    secret: &str,
    name: &str,
    providers: &[(String, String)],
    allowed: Issuers,
) -> Result<Created, TenancyError> {
    let operator = operator(store, secret).await?;
    let project = NewProject::parse(name, providers, allowed).map_err(TenancyError::Invalid)?;
    let (mut work, created) = store.create_project(&operator, &project).await?;
    let made = (Made::Project, &operator);
    recorder
        .record_made(&mut work, &created.project, made)
        .await?;
    work.commit().await?;
    Ok(created)
}

/// A deploy credential of `project`, for the operator who made it, recorded with the operator in
/// the transaction that makes it; another operator's project is not found.
pub async fn issue_deploy_credential(
    (store, recorder): (&impl TenancyStore, &impl Recorder),
    secret: &str,
    project: &ProjectId,
) -> Result<DeployCredential, TenancyError> {
    let operator = owned(store, secret, project).await?;
    let (mut work, credential) = store
        .make_deploy_credential(project, DEPLOY_CREDENTIAL_SECONDS)
        .await?;
    let made = (Made::DeployCredential, &operator);
    recorder.record_made(&mut work, project, made).await?;
    work.commit().await?;
    Ok(credential)
}

/// Whether `secret` lets its bearer deploy `project` now.
pub async fn deploy_allowed(
    store: &impl TenancyStore,
    project: &ProjectId,
    secret: &str,
) -> Result<bool, StoreError> {
    store.deploy_credential_valid(project, secret).await
}

/// The name the operator gave `project`, as `console` shows it; `None` for no such project.
pub async fn project_name(
    store: &impl TenancyStore,
    project: &ProjectId,
) -> Result<Option<String>, StoreError> {
    store.project_name(project).await
}

/// How many project admins `project` has, counting each invited one.
pub async fn project_admins(
    store: &impl TenancyStore,
    project: &ProjectId,
) -> Result<u32, StoreError> {
    store.project_admins(project).await
}
