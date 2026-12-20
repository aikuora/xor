//! Project keys in PostgreSQL, each inside its project's row-level security; a private key is kept
//! only as the master key wrapped it.

use sqlx::PgPool;

use crate::database::{StoreError, in_project};
use crate::ids::ProjectId;

use super::super::domain::{KeyId, ProjectKey, PublicKey, Wrapped};
use super::super::ports::KeyStore;

const KEY: &str = "SELECT key_id::text, public_key, wrapped_private_key FROM project_key";

#[derive(Clone)]
pub struct PgKeys {
    pool: PgPool,
}

impl PgKeys {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn project_key((id, public, wrapped): (String, Vec<u8>, String)) -> Result<ProjectKey, StoreError> {
    let unknown = |what: &str| StoreError::Unknown(what.to_owned());
    Ok(ProjectKey {
        id: KeyId::parse(&id).ok_or_else(|| unknown("a key id"))?,
        public: PublicKey::from_bytes(&public).ok_or_else(|| unknown("a public key"))?,
        wrapped: Wrapped(wrapped),
    })
}

impl KeyStore for PgKeys {
    async fn key(&self, project: &ProjectId) -> Result<Option<ProjectKey>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        sqlx::query_as::<_, (String, Vec<u8>, String)>(KEY)
            .fetch_optional(&mut *transaction)
            .await?
            .map(project_key)
            .transpose()
    }

    async fn keep(
        &self,
        project: &ProjectId,
        public: &PublicKey,
        wrapped: &Wrapped,
    ) -> Result<ProjectKey, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        sqlx::query(
            "INSERT INTO project_key (project_id, public_key, wrapped_private_key)
             VALUES ($1::uuid, $2, $3) ON CONFLICT (project_id) DO NOTHING",
        )
        .bind(project.as_str())
        .bind(public.as_bytes())
        .bind(&wrapped.0)
        .execute(&mut *transaction)
        .await?;
        let row = sqlx::query_as::<_, (String, Vec<u8>, String)>(KEY)
            .fetch_one(&mut *transaction)
            .await?;
        transaction.commit().await?;
        project_key(row)
    }
}
