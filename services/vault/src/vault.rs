//! What every request handler of vault shares: its modules' stores, the key service and the
//! callers it knows.

use link::Link;
use protocol::RequestCheckers;
use sqlx::PgPool;

use crate::callers::{Callers, KnownError, PgHasher, known};
use crate::credentials::PgSealed;
use crate::keys::{Keys, OpenBaoTransit, PgKeys};

/// The service keys, the key service and `conductor`'s public request keys vault starts with.
pub struct Start<'a> {
    /// `OpenBao`, through the one client vault reaches it with.
    pub openbao: Link,
    pub openbao_token: &'a str,
    pub conductor_key: &'a str,
    pub egress_key: &'a str,
    pub requests: &'a RequestCheckers,
}

/// Vault could not start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Callers(#[from] KnownError),
}

#[derive(Clone)]
pub struct Vault {
    pub keys: Keys,
    pub sealed: PgSealed,
    pub hasher: PgHasher,
    pub callers: Callers,
    pub requests: RequestCheckers,
}

impl Vault {
    /// Hashes each caller's service key once, through the database, and reaches the key service
    /// only at its configured address.
    pub async fn start(pool: &PgPool, start: &Start<'_>) -> Result<Self, StartError> {
        let hasher = PgHasher::new(pool.clone());
        let callers = known(&hasher, start.conductor_key, start.egress_key).await?;
        let master = OpenBaoTransit::new(start.openbao.clone(), start.openbao_token);
        Ok(Self {
            keys: Keys::new(PgKeys::new(pool.clone()), master),
            sealed: PgSealed::new(pool.clone()),
            hasher,
            callers,
            requests: start.requests.clone(),
        })
    }
}
