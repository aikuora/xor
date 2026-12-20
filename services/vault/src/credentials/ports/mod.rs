//! What credentials needs from outside: the credentials vault's configuration names, where sealed
//! credentials and spent tickets are kept, and the keys module's opening of sealed bytes.

use std::future::Future;

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::domain::{Credential, Entry, Envelope};

pub trait CredentialSource: Send + Sync {
    /// The credential the configuration gives `connector` of `project`, if any.
    fn credential(&self, project: &ProjectId, connector: &str) -> Option<Credential>;
}

/// How a sealed credential was stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stored {
    /// The entry had none.
    Created,
    /// It took the place of the entry's credential.
    Replaced,
}

pub trait SealedStore: Sync {
    /// Whether a credential of `project` ever carried `ticket`.
    fn spent(
        &self,
        project: &ProjectId,
        ticket: &str,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// Keeps `envelope` as `entry` of `project` and spends its ticket, in place of the entry's
    /// credential if it had one; `None` when the ticket was already spent.
    fn keep(
        &self,
        project: &ProjectId,
        entry: &Entry,
        envelope: &Envelope,
    ) -> impl Future<Output = Result<Option<Stored>, StoreError>> + Send;

    /// The sealed credential of `entry` in `project`, if it has one.
    fn sealed(
        &self,
        project: &ProjectId,
        entry: &Entry,
    ) -> impl Future<Output = Result<Option<Envelope>, StoreError>> + Send;

    /// Deletes the sealed credential of `entry` in `project`; whether it had one. Its ticket
    /// stays spent.
    fn delete(
        &self,
        project: &ProjectId,
        entry: &Entry,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

/// Sealed bytes did not give what they hold.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("the bytes are not sealed with this info for the project's current key")]
    NotOpened,
    #[error("the key service or the database failed: {0}")]
    Failed(String),
}

pub trait Opener: Sync {
    /// What `envelope` holds, when it is sealed for the current key of `project` with `info`.
    fn open(
        &self,
        project: &ProjectId,
        envelope: &Envelope,
        info: &[u8],
    ) -> impl Future<Output = Result<Vec<u8>, OpenError>> + Send;
}
