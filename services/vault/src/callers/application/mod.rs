//! Knowing the callers at start, and admitting a request only from the caller its route answers.

use crate::database::StoreError;

use super::domain::{Caller, Callers};
use super::ports::Hasher;

/// The callers could not be known at start.
#[derive(Debug, thiserror::Error)]
pub enum KnownError {
    #[error("conductor and egress must have different service keys")]
    SameKey,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Why a request is refused before vault does anything else.
#[derive(Debug, thiserror::Error)]
pub enum Refusal {
    #[error("no known service key")]
    Anonymous,
    #[error("this route answers another caller")]
    Other,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The callers by the hashes of their keys, hashed once.
pub async fn known(
    hasher: &impl Hasher,
    conductor_key: &str,
    egress_key: &str,
) -> Result<Callers, KnownError> {
    let conductor = hasher.hash(conductor_key).await?;
    let egress = hasher.hash(egress_key).await?;
    Callers::new(conductor, egress).ok_or(KnownError::SameKey)
}

/// Admits a request whose service key is `presented` only when it is `expected`'s.
pub async fn admit(
    hasher: &impl Hasher,
    callers: &Callers,
    presented: Option<&str>,
    expected: Caller,
) -> Result<(), Refusal> {
    let presented = presented.ok_or(Refusal::Anonymous)?;
    let caller = callers
        .identify(&hasher.hash(presented).await?)
        .ok_or(Refusal::Anonymous)?;
    if caller == expected {
        Ok(())
    } else {
        Err(Refusal::Other)
    }
}
