//! Making a project's key on first ask, and opening bytes sealed for it.

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::domain::{ProjectKey, Sealing};
use super::ports::{Cipher, KeyStore, MasterKey, MasterKeyError};

#[derive(Debug, thiserror::Error)]
pub enum KeysError {
    #[error("the bytes are not sealed for the project's key")]
    OtherKey,
    #[error("the bytes do not open")]
    NotOpened,
    #[error(transparent)]
    MasterKey(#[from] MasterKeyError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The key of `project`, made on its first ask: a fresh pair whose private key is kept only as the
/// master key wrapped it.
pub async fn project_key(
    store: &impl KeyStore,
    master: &impl MasterKey,
    cipher: &impl Cipher,
    project: &ProjectId,
) -> Result<ProjectKey, KeysError> {
    if let Some(key) = store.key(project).await? {
        return Ok(key);
    }
    let (private, public) = cipher.generate();
    let wrapped = master.wrap(&private).await?;
    Ok(store.keep(project, &public, &wrapped).await?)
}

/// What `sealing` holds, when it is sealed for the current key of `project` with its `info`. The
/// private key is unwrapped for this open alone and dropped with it, so every open is one use of
/// the master key, which its key service logs.
pub async fn open(
    store: &impl KeyStore,
    master: &impl MasterKey,
    cipher: &impl Cipher,
    project: &ProjectId,
    sealing: &Sealing<'_>,
) -> Result<Vec<u8>, KeysError> {
    let key = store.key(project).await?.ok_or(KeysError::OtherKey)?;
    if key.id.as_str() != sealing.key {
        return Err(KeysError::OtherKey);
    }
    let private = master.unwrap(&key.wrapped).await?;
    cipher
        .open(&private, sealing.enc, sealing.ciphertext, sealing.info)
        .ok_or(KeysError::NotOpened)
}
