//! The record in conductor's PostgreSQL: entries and their content, appended only.

use sqlx::{PgConnection, PgPool};

use crate::database::{Hold, StoreError, Work, in_project};
use crate::ids::{PersonId, ProjectId, RevocationId, RunId};

use super::super::domain::EntryKind;
use super::super::ports::{NewEntry, RecordStore, RecordedCall, Vouched};

#[derive(Clone)]
pub struct PgRecord {
    pool: PgPool,
}

impl PgRecord {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Appends `entry` and its content on `connection`, the transaction of whoever commits it, and
/// returns the entry's id.
async fn append(
    connection: &mut PgConnection,
    project: &ProjectId,
    entry: NewEntry<'_>,
) -> Result<i64, StoreError> {
    let content: Option<i64> = match entry.content {
        Some(body) => Some(
            sqlx::query_scalar(
                "INSERT INTO record_content (project_id, body) VALUES ($1::uuid, $2)
                 RETURNING id",
            )
            .bind(project.as_str())
            .bind(body)
            .fetch_one(&mut *connection)
            .await?,
        ),
        None => None,
    };
    Ok(sqlx::query_scalar(
        "INSERT INTO record_entry
             (project_id, run_id, kind, connector, method, path, outcome, content_id, issuer,
              subject, person_id, revocation_id)
         VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6, $7, $8, $9, $10, $11::uuid, $12::uuid)
         RETURNING id",
    )
    .bind(project.as_str())
    .bind(entry.run.map(RunId::as_str))
    .bind(entry.kind.as_str())
    .bind(entry.endpoint.map(|endpoint| endpoint.connector.as_str()))
    .bind(entry.endpoint.map(|endpoint| endpoint.method.as_str()))
    .bind(entry.endpoint.map(|endpoint| endpoint.path.as_str()))
    .bind(entry.outcome)
    .bind(content)
    .bind(entry.person.map(|person| person.issuer))
    .bind(entry.person.map(|person| person.subject))
    .bind(entry.actor.map(PersonId::as_str))
    .bind(entry.revocation.map(RevocationId::as_str))
    .fetch_one(&mut *connection)
    .await?)
}

impl RecordStore for PgRecord {
    async fn hold(&self, project: &ProjectId, connector: &str) -> Result<Work, StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        work.hold(project, connector, Hold::Shared).await?;
        Ok(work)
    }

    async fn append(&self, project: &ProjectId, entry: NewEntry<'_>) -> Result<i64, StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        let id = append(work.connection(), project, entry).await?;
        work.commit().await?;
        Ok(id)
    }

    async fn append_in(
        &self,
        work: &mut Work,
        project: &ProjectId,
        entry: NewEntry<'_>,
    ) -> Result<i64, StoreError> {
        append(work.connection(), project, entry).await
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

    /// Only calls recorded before the revocation's own entry count: a call is appended while its
    /// work holds the connector's calls and the revocation's entry while its work holds them
    /// alone, so the entries' ids order them exactly. A revocation without its entry counts every
    /// call.
    async fn calls(
        &self,
        project: &ProjectId,
        (connector, revocation): (&str, &RevocationId),
        seconds: u32,
    ) -> Result<Vec<RecordedCall>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let rows: Vec<(String, bool, bool)> = sqlx::query_as(
            "SELECT c.run_id::text,
                    c.recorded_at < clock_timestamp() - make_interval(secs => $2),
                    EXISTS (SELECT 1 FROM record_entry u
                            WHERE u.kind = 'external_call.uncertain' AND u.run_id = c.run_id)
             FROM record_entry c
             WHERE c.kind = 'external_call' AND c.connector = $1 AND c.run_id IS NOT NULL
               AND c.id < COALESCE((SELECT min(r.id) FROM record_entry r
                                    WHERE r.revocation_id = $3::uuid
                                      AND r.kind IN ('grant.revoked', 'credential.revoked')),
                                   9223372036854775807)
             ORDER BY c.id",
        )
        .bind(connector)
        .bind(f64::from(seconds))
        .bind(revocation.as_str())
        .fetch_all(&mut *transaction)
        .await?;
        transaction.commit().await?;
        rows.into_iter()
            .map(|(run, old, uncertain)| {
                Ok(RecordedCall {
                    run: RunId::parse(&run).map_err(|error| StoreError::Unknown(error.0))?,
                    old,
                    uncertain,
                })
            })
            .collect()
    }
}
