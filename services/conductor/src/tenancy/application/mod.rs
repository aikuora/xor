//! Tenancy's use cases: making the first operator, making a project, giving a builder an hour to
//! deploy it, for the person the operator names or for no one, and checking that credential,
//! storing each provider's client secret once, the project's admins, and the apps it trusts.

mod admins;
mod apps;
mod providers;

pub use admins::{
    is_project_admin, is_team_project, keep_claim, open_invitation, redeem, trusted_issuers,
};
pub use apps::{add_app, app_added, app_issuers, apps, authenticated_app, remove_app};
pub use providers::{SealedSecret, SignInRefusal, sealing, sign_in_client, store_client_secret};

use crate::database::StoreError;
use crate::ids::{DeployCredentialId, OperatorId, PersonId, ProjectId};

use super::domain::{
    DEPLOY_CREDENTIAL_SECONDS, DeployerRefusal, Issuers, NewProject, SUBJECT_MAX_CHARS, deployer,
};
use super::ports::{Created, DeployCredential, Made, People, Recorder, TenancyStore, VaultError};

#[derive(Debug, thiserror::Error)]
pub enum TenancyError {
    #[error("no valid operator credential")]
    Unauthorized,
    #[error("no such project")]
    NotFound,
    #[error("{0}")]
    Invalid(String),
    #[error("this engine has no team issuer, so the team governs no project of it")]
    NoTeamIssuer,
    #[error("the project does not trust that identity provider")]
    Untrusted,
    #[error(
        "a deploy credential names a person of the team issuer, on a project the team governs, or of an identity provider the project trusts"
    )]
    Deployer,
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

/// The operator whose credential `secret` is.
pub async fn operator(store: &impl TenancyStore, secret: &str) -> Result<OperatorId, TenancyError> {
    store
        .operator(secret)
        .await?
        .ok_or(TenancyError::Unauthorized)
}

/// The operator whose credential `secret` is, once it made `project`; another operator's project is
/// not found.
pub async fn owned(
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

/// What an operator asks to make: the project's name, the providers it trusts, each an issuer and
/// the platform's client id there, and whether the builder's team governs it.
pub struct ProjectAsked<'a> {
    pub name: &'a str,
    pub providers: &'a [(String, String)],
    pub team: bool,
}

/// Makes a project for the operator whose credential `secret` is, trusting each provider, an
/// issuer `allowed` lets it trust and the platform's client id there, recorded with the operator
/// in the project's own transaction; a team project only on an engine with a team issuer.
pub async fn create_project(
    (store, recorder): (&impl TenancyStore, &impl Recorder),
    secret: &str,
    asked: &ProjectAsked<'_>,
    allowed: Issuers,
) -> Result<Created, TenancyError> {
    let operator = operator(store, secret).await?;
    let parsed = if asked.team {
        if store.team_issuer().is_none() {
            return Err(TenancyError::NoTeamIssuer);
        }
        NewProject::parse_team(asked.name, asked.providers, allowed)
    } else {
        NewProject::parse(asked.name, asked.providers, allowed)
    };
    let project = parsed.map_err(TenancyError::Invalid)?;
    let (mut work, created) = store.create_project(&operator, &project).await?;
    let made = (Made::Project, &operator);
    recorder
        .record_made(&mut work, &created.project, made)
        .await?;
    work.commit().await?;
    Ok(created)
}

/// A deploy credential of `project`, for the operator who made it, deploying for the person
/// `deployer` names by issuer and subject, found or added, or for no one; recorded with the
/// operator and that person in the transaction that makes it. Another operator's project is not
/// found, and a person of an issuer the project does not trust is refused.
pub async fn issue_deploy_credential(
    (store, people, recorder): (&impl TenancyStore, &impl People, &impl Recorder),
    secret: &str,
    project: &ProjectId,
    deployer: Option<(&str, &str)>,
) -> Result<DeployCredential, TenancyError> {
    let operator = owned(store, secret, project).await?;
    if let Some(named) = deployer {
        trusted_deployer(store, project, named).await?;
    }
    let mut work = store.begin(project).await?;
    let person = match deployer {
        Some(named) => Some(people.person(&mut work, project, named).await?),
        None => None,
    };
    let made = (project, DEPLOY_CREDENTIAL_SECONDS);
    let credential = store
        .make_deploy_credential(&mut work, made, person.as_ref())
        .await?;
    let made = (Made::DeployCredential(person.as_ref()), &operator);
    recorder.record_made(&mut work, project, made).await?;
    work.commit().await?;
    Ok(credential)
}

/// That a deploy credential of `project` may name `person`: one of the team issuer on a team
/// project, or of a provider the project trusts.
async fn trusted_deployer(
    store: &impl TenancyStore,
    project: &ProjectId,
    person: (&str, &str),
) -> Result<(), TenancyError> {
    let mut trusted = store.issuers(project).await?;
    if store.is_team(project).await?
        && let Some(team) = store.team_issuer()
    {
        trusted.push(team.issuer.clone());
    }
    deployer(person, &trusted).map_err(|refusal| match refusal {
        DeployerRefusal::Subject => TenancyError::Invalid(format!(
            "the person's subject must be 1 to {SUBJECT_MAX_CHARS} printable characters"
        )),
        DeployerRefusal::Untrusted => TenancyError::Deployer,
    })
}

/// The deploy credential `secret` is of `project` while it lets its bearer deploy it: its id, and
/// the person it deploys for, if it names one.
pub async fn deploy_credential(
    store: &impl TenancyStore,
    project: &ProjectId,
    secret: &str,
) -> Result<Option<(DeployCredentialId, Option<PersonId>)>, StoreError> {
    store.deploy_credential(project, secret).await
}

/// The name the operator gave `project`, as a governance client shows it; `None` for no such
/// project.
pub async fn project_name(
    store: &impl TenancyStore,
    project: &ProjectId,
) -> Result<Option<String>, StoreError> {
    store.project_name(project).await
}

/// How many project admins `project` has by its own source: each claimed one of a team project,
/// and each invited one of any other.
pub async fn project_admins(
    store: &impl TenancyStore,
    project: &ProjectId,
) -> Result<u32, StoreError> {
    store.project_admins(project).await
}
