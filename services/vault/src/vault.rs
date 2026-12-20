//! What every request handler of vault shares: its modules' stores, the key service, the
//! configured credentials and the callers it knows.

use link::ClientError;
use sqlx::PgPool;

use crate::callers::{Callers, KnownError, PgHasher, known};
use crate::credentials::{ConfiguredCredentials, PgSealed};
use crate::keys::{Keys, OpenBaoTransit, PgKeys};

/// The service keys and the key service vault starts with.
pub struct Start<'a> {
    pub openbao_url: &'a str,
    pub openbao_token: &'a str,
    pub conductor_key: &'a str,
    pub egress_key: &'a str,
}

/// Vault could not start.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("the key service's address is not usable: {0}")]
    KeyService(#[from] ClientError),
    #[error(transparent)]
    Callers(#[from] KnownError),
}

#[derive(Clone)]
pub struct Vault {
    pub keys: Keys,
    pub sealed: PgSealed,
    pub configured: ConfiguredCredentials,
    pub hasher: PgHasher,
    pub callers: Callers,
}

impl Vault {
    /// Hashes each caller's service key once, through the database, and reaches the key service
    /// only at its configured address.
    pub async fn start(
        pool: &PgPool,
        start: &Start<'_>,
        configured: ConfiguredCredentials,
    ) -> Result<Self, StartError> {
        let hasher = PgHasher::new(pool.clone());
        let callers = known(&hasher, start.conductor_key, start.egress_key).await?;
        let master = OpenBaoTransit::new(start.openbao_url, start.openbao_token)?;
        Ok(Self {
            keys: Keys::new(PgKeys::new(pool.clone()), master),
            sealed: PgSealed::new(pool.clone()),
            configured,
            hasher,
            callers,
        })
    }
}
