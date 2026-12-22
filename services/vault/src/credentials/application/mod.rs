//! Storing a sealed credential once it opens for its entry, deleting one, and opening the one
//! credential `egress` asks for.

use protocol::Purpose;

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::domain::{Credential, Entry, NotSealed, Wanted, read};
use super::ports::{CredentialSource, OpenError, Opener, SealedStore, Stored};

/// Why a sealed credential is not stored.
#[derive(Debug, thiserror::Error)]
pub enum StoreRefusal {
    #[error(transparent)]
    NotSealed(#[from] NotSealed),
    #[error("the sealed credential does not open as this entry of this project with its key")]
    NotOpened,
    #[error("the sealed credential's ticket was already spent")]
    Spent,
    #[error("{0}")]
    Failed(String),
}

impl From<StoreError> for StoreRefusal {
    fn from(error: StoreError) -> Self {
        Self::Failed(error.to_string())
    }
}

impl From<OpenError> for StoreRefusal {
    fn from(error: OpenError) -> Self {
        match error {
            OpenError::NotOpened => Self::NotOpened,
            OpenError::Failed(cause) => Self::Failed(cause),
        }
    }
}

/// Stores `body`, one sealed credential, as `entry` of `project`. It is opened once, with the
/// `info` of that entry, the model provider's kind it names and its own ticket, to prove it was
/// sealed for exactly that; what it holds is dropped at once, and only the sealed bytes are kept.
pub async fn store_sealed(
    store: &impl SealedStore,
    opener: &impl Opener,
    project: &ProjectId,
    entry: &Entry,
    body: &[u8],
) -> Result<Stored, StoreRefusal> {
    let envelope = read(body)?;
    envelope.bound_to(entry)?;
    if store.spent(project, &envelope.ticket).await? {
        return Err(StoreRefusal::Spent);
    }
    let held = opener
        .open(project, &envelope, &envelope.info(project, entry))
        .await?;
    if Credential::opened(held).is_none() {
        return Err(StoreRefusal::NotOpened);
    }
    store
        .keep(project, entry, &envelope)
        .await?
        .ok_or(StoreRefusal::Spent)
}

/// Deletes the sealed credential of `entry` in `project`; whether it had one.
pub async fn delete_sealed(
    store: &impl SealedStore,
    project: &ProjectId,
    entry: &Entry,
) -> Result<bool, StoreError> {
    store.delete(project, entry).await
}

/// The credential `wanted` names in `project`: the sealed one when stored, and for a model key
/// only when it was sealed for the kind asked; for a connector without one, the credential the
/// configuration gives it. An OIDC client's secret and a model key are only ever sealed.
pub async fn open_credential(
    store: &impl SealedStore,
    opener: &impl Opener,
    source: &impl CredentialSource,
    project: &ProjectId,
    wanted: &Wanted,
) -> Result<Option<Credential>, OpenError> {
    let entry = wanted.entry();
    let sealed = store
        .sealed(project, entry)
        .await
        .map_err(|error| OpenError::Failed(error.to_string()))?;
    if let Some(envelope) = sealed {
        if !wanted.fits(&envelope) {
            return Ok(None);
        }
        let held = opener
            .open(project, &envelope, &envelope.info(project, entry))
            .await?;
        return Credential::opened(held)
            .map(Some)
            .ok_or(OpenError::NotOpened);
    }
    Ok(match entry.purpose() {
        Purpose::Connector => source.credential(project, entry.name()),
        Purpose::OidcClient | Purpose::Model => None,
    })
}
