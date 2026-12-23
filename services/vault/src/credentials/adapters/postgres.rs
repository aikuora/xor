//! Sealed credentials, spent tickets and spent requests in PostgreSQL, each inside its project's
//! row-level security. Only sealed bytes are kept, with the model provider's kind a model key
//! names; a ticket stays spent after its credential is deleted, and a request until no check
//! accepts it.

use protocol::ProviderKind;
use sqlx::PgPool;

use crate::database::{StoreError, in_project};
use crate::ids::ProjectId;

use super::super::domain::{Entry, Envelope, Spending};
use super::super::ports::{SealedStore, Spent, Stored};

#[derive(Clone)]
pub struct PgSealed {
    pool: PgPool,
}

impl PgSealed {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// The kind a stored row names; the table's check keeps any other out.
fn stored_kind(text: &str) -> Result<ProviderKind, StoreError> {
    ProviderKind::parse(text).ok_or_else(|| StoreError::Unknown(format!("kind {text:?}")))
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
            "INSERT INTO sealed_credential
                 (project_id, purpose, name, kind, key_id, ticket, enc, ciphertext)
             VALUES ($1::uuid, $2, $3, $4, $5::uuid, $6::uuid, $7, $8)",
        )
        .bind(project.as_str())
        .bind(entry.purpose().as_str())
        .bind(entry.name())
        .bind(envelope.kind.map(ProviderKind::as_str))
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

    async fn spend(
        &self,
        project: &ProjectId,
        entry: &Entry,
        spending: &Spending,
        now: i64,
    ) -> Result<Spent, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        sqlx::query("DELETE FROM spent_request WHERE expires_at < to_timestamp($1::bigint)")
            .bind(now)
            .execute(&mut *transaction)
            .await?;
        let spent = sqlx::query(
            "INSERT INTO spent_request (project_id, jti, expires_at)
             VALUES ($1::uuid, $2::uuid, to_timestamp($3::bigint))
             ON CONFLICT DO NOTHING",
        )
        .bind(project.as_str())
        .bind(&spending.jti)
        .bind(spending.until)
        .execute(&mut *transaction)
        .await?;
        if spent.rows_affected() == 0 {
            transaction.commit().await?;
            return Ok(Spent::Already);
        }
        let row = sqlx::query_as::<_, (String, String, Option<String>, Vec<u8>, Vec<u8>)>(
            "SELECT key_id::text, ticket::text, kind, enc, ciphertext FROM sealed_credential
             WHERE purpose = $1 AND name = $2",
        )
        .bind(entry.purpose().as_str())
        .bind(entry.name())
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        let sealed = row
            .map(|(key, ticket, kind, enc, ciphertext)| {
                let kind = kind.as_deref().map(stored_kind).transpose()?;
                Ok::<_, StoreError>(Envelope {
                    key,
                    ticket,
                    kind,
                    enc,
                    ciphertext,
                })
            })
            .transpose()?;
        Ok(Spent::Now(sealed))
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
