//! Connectors' credentials and model providers' keys in conductor's PostgreSQL, each query confined
//! to its project: whether one is live, who entered and revoked it and when, never its bytes.

use protocol::{ModelProvider, ProviderKind};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::database::{Hold, StoreError, Work, in_project, unknown};
use crate::ids::{CredentialId, PersonId, ProjectId};

use super::super::domain::{CredentialState, Holder, Purpose};
use super::super::ports::{CredentialsStore, Entered, Revoked};

/// Records a connector's credential live, in place of the live one, which keeps its id.
const ENTER: &str = "INSERT INTO connector_credential (project_id, connector, entered_by)
    VALUES ($1::uuid, $2, $3::uuid)
    ON CONFLICT (project_id, purpose, connector) WHERE revoked_at IS NULL DO UPDATE
    SET entered_by = excluded.entered_by, entered_at = now()
    RETURNING id::text";

/// Marks the live key of a provider's name entered for another kind revoked and deleted.
const REPLACE_MODEL: &str = "UPDATE connector_credential
    SET revoked_at = now(), revoked_by = $3::uuid, deleted_at = now()
    WHERE purpose = 'model' AND connector = $1 AND kind <> $2 AND revoked_at IS NULL
    RETURNING id::text";

/// Records a provider's key live for its kind, in place of the live one of that kind.
const ENTER_MODEL: &str = "INSERT INTO connector_credential
        (project_id, purpose, connector, kind, entered_by)
    VALUES ($1::uuid, 'model', $2, $3, $4::uuid)
    ON CONFLICT (project_id, purpose, connector) WHERE revoked_at IS NULL DO UPDATE
    SET entered_by = excluded.entered_by, entered_at = now()
    RETURNING id::text";

/// Each name's newest credential that `condition` selects, a live one first.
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

/// The newest connector's credential of a name, or the newest model key of a name and kind.
const CONNECTOR: &str = newest!("WHERE purpose = 'connector' AND connector = $1");
const MODEL_KEY: &str = newest!("WHERE purpose = 'model' AND connector = $1 AND kind = $2");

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

fn state(row: Option<&PgRow>) -> Result<CredentialState, StoreError> {
    Ok(row
        .map(entered)
        .transpose()?
        .map_or(CredentialState::None, |found| found.state))
}

/// What a revoked row was entered for, from its purpose, name and kind.
fn holder(purpose: &str, name: String, kind: Option<&str>) -> Result<Holder, StoreError> {
    match (purpose, kind.map(ProviderKind::parse)) {
        ("connector", None) => Ok(Holder::Connector(name)),
        ("model", Some(Some(kind))) => Ok(Holder::Model { name, kind }),
        _ => Err(unknown(purpose)),
    }
}

impl CredentialsStore for PgCredentials {
    async fn hold(
        &self,
        project: &ProjectId,
        (purpose, name): (Purpose, &str),
    ) -> Result<Work, StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        match purpose {
            Purpose::Connector => work.hold(project, name, Hold::Alone).await?,
            Purpose::Model => work.hold_model(project, name, Hold::Alone).await?,
        }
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

    async fn enter_model(
        &self,
        work: &mut Work,
        (project, person): (&ProjectId, &PersonId),
        provider: &ModelProvider,
    ) -> Result<(CredentialId, Option<CredentialId>), StoreError> {
        let replaced: Option<String> = sqlx::query_scalar(REPLACE_MODEL)
            .bind(&provider.name)
            .bind(provider.kind.as_str())
            .bind(person.as_str())
            .fetch_optional(work.connection())
            .await?;
        let id: String = sqlx::query_scalar(ENTER_MODEL)
            .bind(project.as_str())
            .bind(&provider.name)
            .bind(provider.kind.as_str())
            .bind(person.as_str())
            .fetch_one(work.connection())
            .await?;
        Ok((
            credential(&id)?,
            replaced.as_deref().map(credential).transpose()?,
        ))
    }

    async fn state(&self, work: &mut Work, connector: &str) -> Result<CredentialState, StoreError> {
        let row = sqlx::query(CONNECTOR)
            .bind(connector)
            .fetch_optional(work.connection())
            .await?;
        state(row.as_ref())
    }

    async fn model_state(
        &self,
        work: &mut Work,
        provider: &ModelProvider,
    ) -> Result<CredentialState, StoreError> {
        let row = sqlx::query(MODEL_KEY)
            .bind(&provider.name)
            .bind(provider.kind.as_str())
            .fetch_optional(work.connection())
            .await?;
        state(row.as_ref())
    }

    async fn live(
        &self,
        work: &mut Work,
        (purpose, name): (Purpose, &str),
    ) -> Result<bool, StoreError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM connector_credential
                            WHERE purpose = $1 AND connector = $2 AND revoked_at IS NULL)",
        )
        .bind(purpose.as_str())
        .bind(name)
        .fetch_one(work.connection())
        .await?)
    }

    async fn entered(&self, project: &ProjectId) -> Result<Vec<Entered>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let rows = sqlx::query(newest!("WHERE purpose = 'connector'"))
            .fetch_all(&mut *transaction)
            .await?;
        transaction.commit().await?;
        rows.iter().map(entered).collect()
    }

    async fn model_key(
        &self,
        project: &ProjectId,
        provider: &ModelProvider,
    ) -> Result<Option<Entered>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query(MODEL_KEY)
            .bind(&provider.name)
            .bind(provider.kind.as_str())
            .fetch_optional(&mut *transaction)
            .await?;
        transaction.commit().await?;
        row.as_ref().map(entered).transpose()
    }

    async fn revoke(
        &self,
        work: &mut Work,
        (_, person): (&ProjectId, &PersonId),
        (purpose, name): (Purpose, &str),
    ) -> Result<Option<CredentialId>, StoreError> {
        let id: Option<String> = sqlx::query_scalar(
            "UPDATE connector_credential SET revoked_at = now(), revoked_by = $3::uuid
             WHERE purpose = $1 AND connector = $2 AND revoked_at IS NULL RETURNING id::text",
        )
        .bind(purpose.as_str())
        .bind(name)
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
        let row: Option<(String, String, Option<String>, bool)> = sqlx::query_as(
            "SELECT purpose, connector, kind, deleted_at IS NOT NULL FROM connector_credential
             WHERE id = $1::uuid AND revoked_at IS NOT NULL",
        )
        .bind(id.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        row.map(|(purpose, name, kind, deleted)| {
            Ok(Revoked {
                holder: holder(&purpose, name, kind.as_deref())?,
                deleted,
            })
        })
        .transpose()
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
}
