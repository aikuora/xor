//! Storing a sealed credential once it opens for its entry, deleting one, and opening the one
//! credential a signed request names, once.

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::domain::{Credential, Entry, NotSealed, Spending, Wanted, read};
use super::ports::{OpenError, Opener, SealedStore, Spent, Stored};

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

/// Why a credential was not opened.
#[derive(Debug, thiserror::Error)]
pub enum Unopened {
    #[error("the request was already spent")]
    Spent,
    #[error(transparent)]
    Failed(#[from] OpenError),
}

/// The credential `wanted` names in `project`, for the request `spending`, which it spends at
/// `now`, so the request opens nothing again: the sealed one when stored, and for a model key only
/// when it was sealed for the kind asked. Every credential is only ever sealed.
pub async fn open_credential(
    store: &impl SealedStore,
    opener: &impl Opener,
    (project, wanted): (&ProjectId, &Wanted),
    (spending, now): (&Spending, i64),
) -> Result<Option<Credential>, Unopened> {
    let entry = wanted.entry();
    let spent = store
        .spend(project, entry, spending, now)
        .await
        .map_err(|error| OpenError::Failed(error.to_string()))?;
    let Spent::Now(sealed) = spent else {
        return Err(Unopened::Spent);
    };
    let Some(envelope) = sealed.filter(|envelope| wanted.fits(envelope)) else {
        return Ok(None);
    };
    let held = opener
        .open(project, &envelope, &envelope.info(project, entry))
        .await?;
    Credential::opened(held)
        .map(Some)
        .ok_or(Unopened::Failed(OpenError::NotOpened))
}
