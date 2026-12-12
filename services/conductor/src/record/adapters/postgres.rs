//! The record in conductor's PostgreSQL: entries and their content, appended only.

use sqlx::PgPool;

use crate::database::{StoreError, in_project};
use crate::ids::ProjectId;

use super::super::ports::{NewEntry, RecordStore};

#[derive(Clone)]
pub struct PgRecord {
    pool: PgPool,
}

impl PgRecord {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl RecordStore for PgRecord {
    async fn append(&self, project: &ProjectId, entry: NewEntry<'_>) -> Result<i64, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let content: Option<i64> = match entry.content {
            Some(body) => Some(
                sqlx::query_scalar(
                    "INSERT INTO record_content (project_id, body) VALUES ($1::uuid, $2)
                     RETURNING id",
                )
                .bind(project.as_str())
                .bind(body)
                .fetch_one(&mut *transaction)
                .await?,
            ),
            None => None,
        };
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO record_entry
                 (project_id, run_id, kind, connector, method, path, outcome, content_id)
             VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6, $7, $8) RETURNING id",
        )
        .bind(project.as_str())
        .bind(entry.run.as_str())
        .bind(entry.kind.as_str())
        .bind(entry.endpoint.map(|endpoint| endpoint.connector.as_str()))
        .bind(entry.endpoint.map(|endpoint| endpoint.method.as_str()))
        .bind(entry.endpoint.map(|endpoint| endpoint.path.as_str()))
        .bind(entry.outcome)
        .bind(content)
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(id)
    }
}
