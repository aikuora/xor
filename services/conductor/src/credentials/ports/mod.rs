//! What credentials need from outside: where they are kept, `vault`, which keeps their sealed
//! bytes, deploys' newest version, and the runs and the record a revocation moves.

use std::future::Future;

use protocol::Sealed;

use crate::database::StoreError;
use crate::governance::Scope;
use crate::ids::{CredentialId, PersonId, ProjectId, RevocationId, RunId};
use crate::vault::VaultError;

use super::domain::CredentialState;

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

/// A revoked credential, and whether `vault` deleted it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revoked {
    pub connector: String,
    pub deleted: bool,
}

pub trait CredentialsStore: Sync {
    /// Records `connector`'s credential live, entered by `person` now, in place of the live one.
    fn enter(
        &self,
        project: &ProjectId,
        connector: &str,
        person: &PersonId,
    ) -> impl Future<Output = Result<CredentialId, StoreError>> + Send;

    /// Where `connector`'s credential stands.
    fn state(
        &self,
        project: &ProjectId,
        connector: &str,
    ) -> impl Future<Output = Result<CredentialState, StoreError>> + Send;

    /// For each connector a credential was entered for, its newest.
    fn entered(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<Entered>, StoreError>> + Send;

    /// Marks `connector`'s live credential revoked by `person`; its id, if it had one.
    fn revoke(
        &self,
        project: &ProjectId,
        connector: &str,
        person: &PersonId,
    ) -> impl Future<Output = Result<Option<CredentialId>, StoreError>> + Send;

    /// The revoked credential `credential`, if it is one.
    fn revoked(
        &self,
        project: &ProjectId,
        credential: &CredentialId,
    ) -> impl Future<Output = Result<Option<Revoked>, StoreError>> + Send;

    /// Keeps that `vault` deleted the revoked credential `credential`.
    fn deleted(
        &self,
        project: &ProjectId,
        credential: &CredentialId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// `vault`, which keeps each connector's credential sealed.
pub trait Sealer: Sync {
    fn store(
        &self,
        project: &ProjectId,
        connector: &str,
        sealed: &Sealed,
    ) -> impl Future<Output = Result<(), VaultError>> + Send;

    fn delete(
        &self,
        project: &ProjectId,
        connector: &str,
    ) -> impl Future<Output = Result<(), VaultError>> + Send;
}

/// The connectors the project's newest version calls.
pub trait Connectors: Sync {
    fn connectors(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<String>, StoreError>> + Send;
}

/// The runs and the record an entry or a revocation moves.
pub trait Revocations: Sync {
    /// Records that `person` entered a credential.
    fn record_entered(
        &self,
        project: &ProjectId,
        person: &PersonId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Fails every run that waits or is queued through `scope`, recording each with the
    /// revocation, and records that `person` revoked.
    fn revoked(
        &self,
        acting: (&ProjectId, &PersonId),
        revocation: &RevocationId,
        scope: &Scope,
    ) -> impl Future<Output = Result<Vec<RunId>, StoreError>> + Send;

    /// Whether every call recorded through `scope` is done with.
    fn settled(
        &self,
        project: &ProjectId,
        scope: &Scope,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}
