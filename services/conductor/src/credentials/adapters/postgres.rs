//! Connectors' credentials in conductor's PostgreSQL, each query confined to its project: whether
//! one is live, who entered and revoked it and when, never its bytes.

use std::future::{Future, ready};

use protocol::ProviderKind;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::database::{Hold, StoreError, Work, in_project, unknown};
use crate::ids::{CredentialId, PersonId, ProjectId};

use super::super::domain::CredentialState;
use super::super::ports::{CredentialsStore, Entered, Revoked};

/// Records a connector's credential live, in place of the live one, which keeps its id.
const ENTER: &str = "INSERT INTO connector_credential (project_id, connector, entered_by)
    VALUES ($1::uuid, $2, $3::uuid)
    ON CONFLICT (project_id, connector) WHERE revoked_at IS NULL DO UPDATE
    SET entered_by = excluded.entered_by, entered_at = now()
    RETURNING id::text";

/// Each connector's newest credential that `condition` selects, a live one first.
macro_rules! newest {
    ($condition:literal) => {
        concat!(
            "SELECT DISTINCT ON (connector) id::text AS id, connector,
                    revoked_at IS NULL AS live, entered_by::text AS entered_by,
                    to_char(entered_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
                        AS entered_at
             FROM connector_credential ",
            $condition,
            " ORDER BY connector, revoked_at IS NULL DESC, revoked_at DESC"
        )
    };
}

#[derive(Clone)]
pub struct PgCredentials {
    pool: PgPool,
}

impl PgCredentials {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn credential(id: &str) -> Result<CredentialId, StoreError> {
    CredentialId::parse(id).map_err(|error| unknown(&error.0))
}

fn entered(row: &PgRow) -> Result<Entered, StoreError> {
    let id = credential(&row.try_get::<String, _>("id")?)?;
    let entered_by: Option<String> = row.try_get("entered_by")?;
    Ok(Entered {
        connector: row.try_get("connector")?,
        state: if row.try_get("live")? {
            CredentialState::Live(id)
        } else {
            CredentialState::Revoked(id)
        },
        by: entered_by
            .map(|person| PersonId::parse(&person).map_err(|error| unknown(&error.0)))
            .transpose()?,
        at: row.try_get("entered_at")?,
    })
}

impl CredentialsStore for PgCredentials {
    async fn hold(&self, project: &ProjectId, connector: &str) -> Result<Work, StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        work.hold(project, connector, Hold::Alone).await?;
        Ok(work)
    }

    async fn enter(
        &self,
        work: &mut Work,
        (project, person): (&ProjectId, &PersonId),
        connector: &str,
    ) -> Result<CredentialId, StoreError> {
        let id: String = sqlx::query_scalar(ENTER)
            .bind(project.as_str())
            .bind(connector)
            .bind(person.as_str())
            .fetch_one(work.connection())
            .await?;
        credential(&id)
    }

    async fn state(&self, work: &mut Work, connector: &str) -> Result<CredentialState, StoreError> {
        let row = sqlx::query(newest!("WHERE connector = $1"))
            .bind(connector)
            .fetch_optional(work.connection())
            .await?;
        Ok(row
            .as_ref()
            .map(entered)
            .transpose()?
            .map_or(CredentialState::None, |found| found.state))
    }

    async fn entered(&self, project: &ProjectId) -> Result<Vec<Entered>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let rows = sqlx::query(newest!(""))
            .fetch_all(&mut *transaction)
            .await?;
        transaction.commit().await?;
        rows.iter().map(entered).collect()
    }

    async fn revoke(
        &self,
        work: &mut Work,
        (_, person): (&ProjectId, &PersonId),
        connector: &str,
    ) -> Result<Option<CredentialId>, StoreError> {
        let id: Option<String> = sqlx::query_scalar(
            "UPDATE connector_credential SET revoked_at = now(), revoked_by = $2::uuid
             WHERE connector = $1 AND revoked_at IS NULL RETURNING id::text",
        )
        .bind(connector)
        .bind(person.as_str())
        .fetch_optional(work.connection())
        .await?;
        id.as_deref().map(credential).transpose()
    }

    async fn revoked(
        &self,
        project: &ProjectId,
        id: &CredentialId,
    ) -> Result<Option<Revoked>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row: Option<(String, bool)> = sqlx::query_as(
            "SELECT connector, deleted_at IS NOT NULL FROM connector_credential
             WHERE id = $1::uuid AND revoked_at IS NOT NULL",
        )
        .bind(id.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(row.map(|(connector, deleted)| Revoked { connector, deleted }))
    }

    async fn deleted(&self, work: &mut Work, id: &CredentialId) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE connector_credential SET deleted_at = now()
             WHERE id = $1::uuid AND revoked_at IS NOT NULL AND deleted_at IS NULL",
        )
        .bind(id.as_str())
        .execute(work.connection())
        .await?;
        Ok(())
    }

    fn model_key_live(
        &self,
        _project: &ProjectId,
        _name: &str,
        _kind: ProviderKind,
    ) -> impl Future<Output = Result<bool, StoreError>> {
        // `connector_credential` keeps connectors' credentials only, so no model key is live.
        ready(Ok(false))
    }
}
