//! The record in conductor's PostgreSQL: entries and their content, appended only.

use sqlx::PgPool;

use crate::database::{StoreError, in_project};
use crate::ids::ProjectId;

use super::super::domain::EntryKind;
use super::super::ports::{NewEntry, RecordStore, Vouched};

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
                 (project_id, run_id, kind, connector, method, path, outcome, content_id, issuer,
                  subject)
             VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
        )
        .bind(project.as_str())
        .bind(entry.run.map(crate::ids::RunId::as_str))
        .bind(entry.kind.as_str())
        .bind(entry.endpoint.map(|endpoint| endpoint.connector.as_str()))
        .bind(entry.endpoint.map(|endpoint| endpoint.method.as_str()))
        .bind(entry.endpoint.map(|endpoint| endpoint.path.as_str()))
        .bind(entry.outcome)
        .bind(content)
        .bind(entry.person.map(|person| person.issuer))
        .bind(entry.person.map(|person| person.subject))
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(id)
    }

    async fn count_about(
        &self,
        project: &ProjectId,
        kind: EntryKind,
        person: Vouched<'_>,
        seconds: u32,
    ) -> Result<u32, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM record_entry
             WHERE kind = $1 AND issuer = $2 AND subject = $3
               AND recorded_at > now() - make_interval(secs => $4)",
        )
        .bind(kind.as_str())
        .bind(person.issuer)
        .bind(person.subject)
        .bind(f64::from(seconds))
        .fetch_one(&mut *transaction)
        .await?;
        u32::try_from(count).map_err(|_| StoreError::Unknown(count.to_string()))
    }
}
