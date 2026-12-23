//! The review setting and each version's review in conductor's PostgreSQL, each query confined to
//! its project: a project's setting is one row, made the first time it is set, and a review is one
//! row per version and manifest, never changed.

use sqlx::PgConnection;

use crate::database::{StoreError, Work, in_project, unknown};
use crate::ids::{PersonId, ProjectId};

use super::super::domain::Approved;
use super::super::ports::{ReviewStore, Setting};
use super::postgres::PgGovernance;

/// Serializes the approvals of a project's changes and the changes of its review setting, so each
/// is judged on what the one before left, even before the setting's row exists.
const REVIEW_LOCK: &str = "SELECT pg_advisory_xact_lock(hashtext('xor.review'), hashtext($1))";

/// The setting `connection`'s project keeps, if it was ever set.
async fn setting(connection: &mut PgConnection) -> Result<Option<Setting>, StoreError> {
    let row: Option<(bool, String, String)> = sqlx::query_as(
        "SELECT required, set_by::text,
                to_char(set_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
         FROM project_review",
    )
    .fetch_optional(connection)
    .await?;
    let Some((required, set_by, set_at)) = row else {
        return Ok(None);
    };
    let set_by = PersonId::parse(&set_by).map_err(|error| unknown(&error.0))?;
    Ok(Some(Setting {
        required,
        set_by,
        set_at,
    }))
}

/// The project admin who reviewed the changes `reviewed` names in `connection`'s project, if one
/// did.
async fn reviewer(
    connection: &mut PgConnection,
    reviewed: &Approved,
) -> Result<Option<PersonId>, StoreError> {
    let person: Option<String> = sqlx::query_scalar(
        "SELECT person_id::text FROM changes_review
         WHERE version_id = $1::uuid AND manifest_hash = decode($2, 'hex')",
    )
    .bind(reviewed.version.as_str())
    .bind(&reviewed.hash)
    .fetch_optional(connection)
    .await?;
    person
        .map(|person| PersonId::parse(&person).map_err(|error| unknown(&error.0)))
        .transpose()
}

impl ReviewStore for PgGovernance {
    async fn hold_review(&self, work: &mut Work, project: &ProjectId) -> Result<(), StoreError> {
        sqlx::query(REVIEW_LOCK)
            .bind(project.as_str())
            .execute(work.connection())
            .await?;
        Ok(())
    }

    async fn setting(&self, project: &ProjectId) -> Result<Option<Setting>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        setting(&mut transaction).await
    }

    async fn setting_in(&self, work: &mut Work) -> Result<Option<Setting>, StoreError> {
        setting(work.connection()).await
    }

    async fn set(
        &self,
        work: &mut Work,
        (project, person): (&ProjectId, &PersonId),
        required: bool,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO project_review (project_id, required, set_by) VALUES ($1::uuid, $2, $3::uuid)
             ON CONFLICT (project_id) DO UPDATE
             SET required = excluded.required, set_by = excluded.set_by, set_at = now()",
        )
        .bind(project.as_str())
        .bind(required)
        .bind(person.as_str())
        .execute(work.connection())
        .await?;
        Ok(())
    }

    async fn reviewer(
        &self,
        project: &ProjectId,
        reviewed: &Approved,
    ) -> Result<Option<PersonId>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        reviewer(&mut transaction, reviewed).await
    }

    async fn reviewer_in(
        &self,
        work: &mut Work,
        reviewed: &Approved,
    ) -> Result<Option<PersonId>, StoreError> {
        reviewer(work.connection(), reviewed).await
    }

    async fn review(
        &self,
        work: &mut Work,
        (project, person): (&ProjectId, &PersonId),
        reviewed: &Approved,
    ) -> Result<(), StoreError> {
        sqlx::query(
            "INSERT INTO changes_review (project_id, version_id, manifest_hash, person_id)
             VALUES ($1::uuid, $2::uuid, decode($3, 'hex'), $4::uuid)",
        )
        .bind(project.as_str())
        .bind(reviewed.version.as_str())
        .bind(&reviewed.hash)
        .bind(person.as_str())
        .execute(work.connection())
        .await?;
        Ok(())
    }
}
