//! What credentials need from outside: where they are kept, `vault`, which keeps their sealed
//! bytes, deploys' newest version, and the runs and the record an entry or a revocation moves.

use std::future::Future;

use protocol::{ModelProvider, Sealed};

use crate::database::{StoreError, Work};
use crate::ids::{CredentialId, PersonId, ProjectId, RevocationId, RunId};
use crate::vault::VaultError;

use super::domain::{CredentialState, Holder, Purpose};

/// A credential entered: by whom, when it was, in RFC 3339, and whether it is live.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entered {
    pub connector: String,
    pub state: CredentialState,
    /// Who entered it; `None` for a credential no one entered through console, such as a
    /// fixture's.
    pub by: Option<PersonId>,
    pub at: String,
}

/// A revoked credential: what it was entered for, and whether `vault` deleted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revoked {
    pub holder: Holder,
    pub deleted: bool,
}

pub trait CredentialsStore: Sync {
    /// A work of `project` that holds the calls through the credential of `keyed`'s purpose and
    /// name alone: no call through it is recorded, and no other entry or revocation of it
    /// happens, until the work ends.
    fn hold(
        &self,
        project: &ProjectId,
        keyed: (Purpose, &str),
    ) -> impl Future<Output = Result<Work, StoreError>> + Send;

    /// Records, as part of `work`, `connector`'s credential live, entered by `person` now, in place
    /// of the live one.
    fn enter(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        connector: &str,
    ) -> impl Future<Output = Result<CredentialId, StoreError>> + Send;

    /// Records, as part of `work`, a key of `provider` live, entered by `person` now, in place of
    /// the live one of its name and kind; a live one of its name and another kind is marked
    /// revoked by `person` and deleted, since `vault` keeps one key per name and the new one took
    /// its place there. The new key's id, and the revoked one's, if any.
    fn enter_model(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        provider: &ModelProvider,
    ) -> impl Future<Output = Result<(CredentialId, Option<CredentialId>), StoreError>> + Send;

    /// Where `connector`'s credential stands, read as part of `work`.
    fn state(
        &self,
        work: &mut Work,
        connector: &str,
    ) -> impl Future<Output = Result<CredentialState, StoreError>> + Send;

    /// Where `provider`'s key stands for its name and kind, read as part of `work`.
    fn model_state(
        &self,
        work: &mut Work,
        provider: &ModelProvider,
    ) -> impl Future<Output = Result<CredentialState, StoreError>> + Send;

    /// Whether a credential of `keyed`'s purpose and name is live, of any kind, read as part of
    /// `work`.
    fn live(
        &self,
        work: &mut Work,
        keyed: (Purpose, &str),
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// For each connector a credential was entered for, its newest.
    fn entered(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<Entered>, StoreError>> + Send;

    /// The newest key entered for `provider`'s name and kind, if any; `connector` names the
    /// provider.
    fn model_key(
        &self,
        project: &ProjectId,
        provider: &ModelProvider,
    ) -> impl Future<Output = Result<Option<Entered>, StoreError>> + Send;

    /// Marks, as part of `work`, the live credential of `keyed`'s purpose and name revoked by
    /// `person`; its id, if it had one.
    fn revoke(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        keyed: (Purpose, &str),
    ) -> impl Future<Output = Result<Option<CredentialId>, StoreError>> + Send;

    /// The revoked credential `credential`, if it is one.
    fn revoked(
        &self,
        project: &ProjectId,
        credential: &CredentialId,
    ) -> impl Future<Output = Result<Option<Revoked>, StoreError>> + Send;

    /// Keeps, as part of `work`, that `vault` deleted the revoked credential `credential`.
    fn deleted(
        &self,
        work: &mut Work,
        credential: &CredentialId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// `vault`, which keeps each credential sealed, by its project, purpose and name.
pub trait Sealer: Sync {
    fn store(
        &self,
        project: &ProjectId,
        keyed: (Purpose, &str),
        sealed: &Sealed,
    ) -> impl Future<Output = Result<(), VaultError>> + Send;

    fn delete(
        &self,
        project: &ProjectId,
        keyed: (Purpose, &str),
    ) -> impl Future<Output = Result<(), VaultError>> + Send;
}

/// What the project's newest version declares: the connectors it calls and its model providers.
pub trait Deployed: Sync {
    fn connectors(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<String>, StoreError>> + Send;

    fn providers(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<ModelProvider>, StoreError>> + Send;
}

/// The runs and the record an entry or a revocation moves.
pub trait Revocations: Sync {
    /// Records, as part of `work`, that `person` entered a credential.
    fn record_entered(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records, as part of `work`, that `person` revoked a credential, naming the revocation.
    fn record_revoked(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        revocation: &RevocationId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Fails every run that waits or is queued through `connector`, recording each with the
    /// revocation.
    fn fail(
        &self,
        project: &ProjectId,
        revocation: &RevocationId,
        connector: &str,
    ) -> impl Future<Output = Result<Vec<RunId>, StoreError>> + Send;

    /// Whether every call recorded through `connector` before `revocation` is done with.
    fn settled(
        &self,
        project: &ProjectId,
        connector: &str,
        revocation: &RevocationId,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// Whether every model call recorded through `provider`'s name and kind before `revocation`
    /// has its outcome, or was marked uncertain once older than `egress` may still take on it.
    fn model_settled(
        &self,
        project: &ProjectId,
        provider: &ModelProvider,
        revocation: &RevocationId,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}
