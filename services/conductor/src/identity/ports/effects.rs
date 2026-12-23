//! What an admin act's effect needs from the modules it changes: governance for approving a
//! version and setting the review, credentials for entering and revoking a connector's credential
//! or a model provider's key, tenancy for adding and removing an app, and `vault` for the project's
//! key a credential is sealed for.

use std::future::Future;

use protocol::{ModelProvider, ProjectKey, Sealed};

use crate::database::StoreError;
use crate::ids::{PersonId, ProjectId, RevocationId, VersionId};
use crate::vault::VaultError;

/// Why an act's effect was not performed; the act stays unperformed.
#[derive(Debug, thiserror::Error)]
pub enum EffectRefusal {
    #[error(
        "the version is not the project's newest, or its manifest is not the one shown; ask again for the newest"
    )]
    Outdated,
    #[error("the connector or model provider has no live credential")]
    NoCredential,
    #[error("the sealed credential does not name this act's ticket")]
    OtherTicket,
    #[error("the sealed key is not sealed for the kind of its model provider")]
    OtherKind,
    #[error("the project does not trust the app's issuer")]
    Untrusted,
    #[error("a project lists that app at the issuer already")]
    AppListed,
    #[error(
        "that is the project's own platform client at the issuer, whose tokens sign its project admins in"
    )]
    PlatformClient,
    #[error("the project lists no such app")]
    NoApp,
    /// The person who deployed the version approves its changes while the review setting is on.
    #[error("review.deployer")]
    Deployer,
    /// The project admin who reviewed the version approves its changes again.
    #[error("review.same_person")]
    SamePerson,
    /// The review setting is turned on while the project has fewer than two project admins.
    #[error("review.too_few_admins")]
    TooFewAdmins,
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The modules that perform each act's effect, as `person` of `project`.
pub trait Effects: Sync {
    /// The project's public key for sealing, and its id.
    fn project_key(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<ProjectKey, VaultError>> + Send;

    /// Approves the changes of the version `act` names, only while it is the project's newest
    /// with that manifest, as the project's review setting allows; how many more approvals they
    /// need.
    fn approve(
        &self,
        acting: (&ProjectId, &PersonId),
        version: (&VersionId, &str),
    ) -> impl Future<Output = Result<u32, EffectRefusal>> + Send;

    /// Turns the project's review setting on, when `required`, or off, recorded with its person.
    fn set_review(
        &self,
        acting: (&ProjectId, &PersonId),
        required: bool,
    ) -> impl Future<Output = Result<(), EffectRefusal>> + Send;

    /// Stores `sealed` in `vault` as `connector`'s credential, and records it live.
    fn enter(
        &self,
        acting: (&ProjectId, &PersonId),
        connector: &str,
        sealed: &Sealed,
    ) -> impl Future<Output = Result<(), EffectRefusal>> + Send;

    /// Revokes `connector`'s live credential; the revocation.
    fn revoke(
        &self,
        acting: (&ProjectId, &PersonId),
        connector: &str,
    ) -> impl Future<Output = Result<RevocationId, EffectRefusal>> + Send;

    /// Stores `sealed` in `vault` as `provider`'s key, and records it live.
    fn enter_model(
        &self,
        acting: (&ProjectId, &PersonId),
        provider: &ModelProvider,
        sealed: &Sealed,
    ) -> impl Future<Output = Result<(), EffectRefusal>> + Send;

    /// Revokes the live key of the model provider `name`; the revocation.
    fn revoke_model(
        &self,
        acting: (&ProjectId, &PersonId),
        name: &str,
    ) -> impl Future<Output = Result<RevocationId, EffectRefusal>> + Send;

    /// Adds the app `(issuer, client_id)`, recorded with its person; the secret it is given.
    fn add_app(
        &self,
        acting: (&ProjectId, &PersonId),
        app: (&str, &str),
    ) -> impl Future<Output = Result<String, EffectRefusal>> + Send;

    /// Removes the app `(issuer, client_id)`, recorded with its person.
    fn remove_app(
        &self,
        acting: (&ProjectId, &PersonId),
        app: (&str, &str),
    ) -> impl Future<Output = Result<(), EffectRefusal>> + Send;
}
