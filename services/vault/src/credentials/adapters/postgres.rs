//! Sealed credentials and spent tickets in PostgreSQL, each inside its project's row-level
//! security. Only sealed bytes are kept; a ticket stays spent after its credential is deleted.

use sqlx::PgPool;

use crate::database::{StoreError, in_project};
use crate::ids::ProjectId;

use super::super::domain::{Entry, Envelope};
use super::super::ports::{SealedStore, Stored};

#[derive(Clone)]
pub struct PgSealed {
    pool: PgPool,
}

impl PgSealed {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl SealedStore for PgSealed {
    async fn spent(&self, project: &ProjectId, ticket: &str) -> Result<bool, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        Ok(
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM spent_ticket WHERE ticket = $1::uuid)",
            )
            .bind(ticket)
            .fetch_one(&mut *transaction)
            .await?,
        )
    }

    async fn keep(
        &self,
        project: &ProjectId,
        entry: &Entry,
        envelope: &Envelope,
    ) -> Result<Option<Stored>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let spent = sqlx::query(
            "INSERT INTO spent_ticket (project_id, ticket) VALUES ($1::uuid, $2::uuid)
             ON CONFLICT DO NOTHING",
        )
        .bind(project.as_str())
        .bind(&envelope.ticket)
        .execute(&mut *transaction)
        .await?;
        if spent.rows_affected() == 0 {
            return Ok(None);
        }
        let replaced =
            sqlx::query("DELETE FROM sealed_credential WHERE purpose = $1 AND name = $2")
                .bind(entry.purpose().as_str())
                .bind(entry.name())
                .execute(&mut *transaction)
                .await?;
        sqlx::query(
            "INSERT INTO sealed_credential (project_id, purpose, name, key_id, ticket, enc, ciphertext)
             VALUES ($1::uuid, $2, $3, $4::uuid, $5::uuid, $6, $7)",
        )
        .bind(project.as_str())
        .bind(entry.purpose().as_str())
        .bind(entry.name())
        .bind(&envelope.key)
        .bind(&envelope.ticket)
        .bind(&envelope.enc)
        .bind(&envelope.ciphertext)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(Some(if replaced.rows_affected() == 0 {
            Stored::Created
        } else {
            Stored::Replaced
        }))
    }

    async fn sealed(
        &self,
        project: &ProjectId,
        entry: &Entry,
    ) -> Result<Option<Envelope>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query_as::<_, (String, String, Vec<u8>, Vec<u8>)>(
            "SELECT key_id::text, ticket::text, enc, ciphertext FROM sealed_credential
             WHERE purpose = $1 AND name = $2",
        )
        .bind(entry.purpose().as_str())
        .bind(entry.name())
        .fetch_optional(&mut *transaction)
        .await?;
        Ok(row.map(|(key, ticket, enc, ciphertext)| Envelope {
            key,
            ticket,
            enc,
            ciphertext,
        }))
    }

    async fn delete(&self, project: &ProjectId, entry: &Entry) -> Result<bool, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let deleted = sqlx::query("DELETE FROM sealed_credential WHERE purpose = $1 AND name = $2")
            .bind(entry.purpose().as_str())
            .bind(entry.name())
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        Ok(deleted.rows_affected() > 0)
    }
}
