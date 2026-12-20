//! Service keys hashed by PostgreSQL's `sha256()`, as every secret of the platform is, so vault
//! holds no hashing code of its own.

use sqlx::PgPool;

use crate::database::StoreError;

use super::super::domain::KeyHash;
use super::super::ports::Hasher;

#[derive(Clone)]
pub struct PgHasher {
    pool: PgPool,
}

impl PgHasher {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl Hasher for PgHasher {
    async fn hash(&self, key: &str) -> Result<KeyHash, StoreError> {
        let hash: Vec<u8> = sqlx::query_scalar("SELECT sha256(convert_to($1, 'UTF8'))")
            .bind(key)
            .fetch_one(&self.pool)
            .await?;
        Ok(KeyHash(hash))
    }
}
