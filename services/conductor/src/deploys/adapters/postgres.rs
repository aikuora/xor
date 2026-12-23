//! Deploys' store in PostgreSQL: each version and the component its build kept inside its project's
//! row-level security, and the work function, the one query that reads across projects, which only
//! answers their ids.

use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};

use crate::database::{StoreError, Work, in_project, projects_answered};
use crate::ids::{PersonId, ProjectId, VersionId};

use super::super::domain::{Change, VersionState};
use super::super::ports::{
    Build, Deployer, DeploysStore, Finished, Finishing, Kept, Listed, StoredVersion,
};

/// Serializes the numbering of a project's versions, so two uploads never take the same number.
const NUMBERING_LOCK: &str = "SELECT pg_advisory_xact_lock(hashtext('xor.version'), hashtext($1))";

fn unknown(what: &str) -> StoreError {
    StoreError::Unknown(what.chars().take(64).collect())
}

fn number(value: i32) -> Result<u32, StoreError> {
    u32::try_from(value).map_err(|_| unknown(&value.to_string()))
}

/// The changes a version keeps as JSON; none while it builds or once it was refused.
fn changes_of(text: Option<String>) -> Result<Vec<Change>, StoreError> {
    text.map_or_else(
        || Ok(Vec::new()),
        |text| serde_json::from_str(&text).map_err(|error| unknown(&error.to_string())),
    )
}

/// The version `row` holds, as reading one answers it.
fn stored(row: &PgRow) -> Result<StoredVersion, StoreError> {
    let (id, state) = id_and_state(row)?;
    Ok(StoredVersion {
        id,
        deployed_by: deployed_by(row)?,
        state,
        refusal: row.try_get("refusal")?,
        changes: changes_of(row.try_get("changes")?)?,
        manifest: row.try_get("manifest")?,
        hash: row.try_get("hash")?,
    })
}

/// The person who deployed the version a row keeps, if its deploy named one.
fn deployed_by(row: &PgRow) -> Result<Option<PersonId>, StoreError> {
    let person: Option<String> = row.try_get("deployed_by")?;
    person
        .map(|person| PersonId::parse(&person).map_err(|error| unknown(&error.0)))
        .transpose()
}

/// A listed version's id and state.
fn id_and_state(row: &PgRow) -> Result<(VersionId, VersionState), StoreError> {
    let id: String = row.try_get("id")?;
    let state: String = row.try_get("state")?;
    let id = VersionId::parse(&id).map_err(|error| unknown(&error.0))?;
    Ok((
        id,
        VersionState::parse(&state).ok_or_else(|| unknown(&state))?,
    ))
}

/// A version as the project's list of versions shows it.
fn listed(row: &PgRow) -> Result<Listed, StoreError> {
    let (version, state) = id_and_state(row)?;
    Ok(Listed {
        version,
        number: number(row.try_get("number")?)?,
        state,
        deployed_at: row.try_get("at")?,
        refusal: row.try_get("refusal")?,
        changes: changes_of(row.try_get("changes")?)?,
    })
}

/// Whether `version` builds, holding its row until `connection`'s transaction ends, so its
/// component is stored and its build finished one after the other, each judged on what the other
/// left: a component is never replaced once its version is no longer building.
async fn held_building(
    connection: &mut PgConnection,
    version: &VersionId,
) -> Result<bool, StoreError> {
    let held =
        sqlx::query("SELECT 1 FROM version WHERE id = $1::uuid AND state = 'building' FOR UPDATE")
            .bind(version.as_str())
            .fetch_optional(connection)
            .await?;
    Ok(held.is_some())
}

/// Why `version`'s build cannot end as `finished`, holding its row when it can: it no longer
/// builds, or it would become active without the component its build reported kept for it.
async fn unfinishable(
    connection: &mut PgConnection,
    version: &VersionId,
    finished: &Finished,
) -> Result<Option<Finishing>, StoreError> {
    if !held_building(connection, version).await? {
        return Ok(Some(Finishing::NotBuilding));
    }
    if let Finished::Active {
        component_sha256, ..
    } = finished
        && !component_is(connection, version, component_sha256).await?
    {
        return Ok(Some(Finishing::OtherComponent));
    }
    Ok(None)
}

/// Whether the component kept for `version` has the SHA-256 `sha256`, in lowercase hexadecimal.
async fn component_is(
    connection: &mut PgConnection,
    version: &VersionId,
    sha256: &str,
) -> Result<bool, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM version_artifact
                        WHERE version_id = $1::uuid AND encode(sha256, 'hex') = $2)",
    )
    .bind(version.as_str())
    .bind(sha256)
    .fetch_one(connection)
    .await?)
}

#[derive(Clone)]
pub struct PgDeploys {
    pool: PgPool,
}

impl PgDeploys {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// The newest active version `connection`'s project keeps, if any.
async fn newest(connection: &mut PgConnection) -> Result<Option<Kept>, StoreError> {
    let row = sqlx::query(
        "SELECT id::text AS id, number, encode(manifest_hash, 'hex') AS hash, manifest,
                deployed_by::text AS deployed_by
         FROM version WHERE state = 'active' ORDER BY number DESC LIMIT 1",
    )
    .fetch_optional(connection)
    .await?;
    row.map(|row| {
        let id: String = row.try_get("id")?;
        Ok(Kept {
            version: VersionId::parse(&id).map_err(|error| unknown(&error.0))?,
            number: number(row.try_get("number")?)?,
            hash: row.try_get("hash")?,
            manifest: row.try_get("manifest")?,
            deployed_by: deployed_by(&row)?,
        })
    })
    .transpose()
}

impl DeploysStore for PgDeploys {
    async fn add_version(
        &self,
        project: &ProjectId,
        bundle: &str,
        deployer: &Deployer,
    ) -> Result<(Work, (VersionId, u32)), StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        sqlx::query(NUMBERING_LOCK)
            .bind(project.as_str())
            .execute(work.connection())
            .await?;
        let (id, added): (String, i32) = sqlx::query_as(
            "INSERT INTO version (project_id, number, state, bundle, deploy_credential_id,
                                  deployed_by)
             SELECT $1::uuid, coalesce(max(number), 0) + 1, 'building', $2, $3::uuid, $4::uuid
             FROM version
             RETURNING id::text, number",
        )
        .bind(project.as_str())
        .bind(bundle)
        .bind(deployer.credential.as_str())
        .bind(deployer.person.as_ref().map(PersonId::as_str))
        .fetch_one(work.connection())
        .await?;
        let version = VersionId::parse(&id).map_err(|error| unknown(&error.0))?;
        Ok((work, (version, number(added)?)))
    }

    async fn version(
        &self,
        project: &ProjectId,
        number: u32,
    ) -> Result<Option<StoredVersion>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let Some(row) = sqlx::query(
            "SELECT id::text AS id, state, refusal, changes::text AS changes, manifest,
                    encode(manifest_hash, 'hex') AS hash, deployed_by::text AS deployed_by
             FROM version WHERE number = $1",
        )
        .bind(i64::from(number))
        .fetch_optional(&mut *transaction)
        .await?
        else {
            return Ok(None);
        };
        stored(&row).map(Some)
    }

    async fn versions(&self, project: &ProjectId, limit: u32) -> Result<Vec<Listed>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let rows = sqlx::query(
            "SELECT id::text AS id, number, state, refusal, changes::text AS changes,
                    to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at
             FROM version ORDER BY number DESC LIMIT $1",
        )
        .bind(i64::from(limit))
        .fetch_all(&mut *transaction)
        .await?;
        rows.iter().map(listed).collect()
    }

    async fn next_build(&self, project: &ProjectId) -> Result<Option<Build>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query(
            "SELECT id::text AS id, bundle FROM version WHERE state = 'building' ORDER BY number LIMIT 1",
        )
        .fetch_optional(&mut *transaction)
        .await?;
        row.map(|row| {
            let id: String = row.try_get("id")?;
            Ok(Build {
                version: VersionId::parse(&id).map_err(|error| unknown(&error.0))?,
                bundle: row.try_get("bundle")?,
            })
        })
        .transpose()
    }

    async fn building(&self, project: &ProjectId, version: &VersionId) -> Result<bool, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM version WHERE id = $1::uuid AND state = 'building')",
        )
        .bind(version.as_str())
        .fetch_one(&mut *transaction)
        .await?)
    }

    async fn newest(&self, project: &ProjectId) -> Result<Option<Kept>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        newest(&mut transaction).await
    }

    async fn newest_in(&self, work: &mut Work) -> Result<Option<Kept>, StoreError> {
        newest(work.connection()).await
    }

    async fn finish(
        &self,
        project: &ProjectId,
        version: &VersionId,
        finished: &Finished,
    ) -> Result<(Work, Finishing), StoreError> {
        let (state, manifest, refusal, changes) = match finished {
            Finished::Active {
                manifest, changes, ..
            } => (
                VersionState::Active,
                Some(manifest.as_str()),
                None,
                Some(serde_json::to_string(changes).map_err(|error| unknown(&error.to_string()))?),
            ),
            Finished::Refused(reason) => (VersionState::Refused, None, Some(reason.as_str()), None),
        };
        let mut work = Work::begin(&self.pool, project).await?;
        if let Some(refused) = unfinishable(work.connection(), version, finished).await? {
            return Ok((work, refused));
        }
        sqlx::query(
            "UPDATE version SET state = $2, manifest = $3::text, refusal = $4::text,
                    manifest_hash = sha256(convert_to($3::text, 'UTF8')), changes = $5::jsonb
             WHERE id = $1::uuid AND state = 'building'",
        )
        .bind(version.as_str())
        .bind(state.as_str())
        .bind(manifest)
        .bind(refusal)
        .bind(changes)
        .execute(work.connection())
        .await?;
        Ok((work, Finishing::Kept))
    }

    async fn keep_component(
        &self,
        project: &ProjectId,
        version: &VersionId,
        component: &[u8],
    ) -> Result<bool, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        if !held_building(&mut transaction, version).await? {
            return Ok(false);
        }
        sqlx::query(
            "INSERT INTO version_artifact (project_id, version_id, component)
             VALUES ($1::uuid, $2::uuid, $3)
             ON CONFLICT (project_id, version_id)
             DO UPDATE SET component = EXCLUDED.component, stored_at = now()",
        )
        .bind(project.as_str())
        .bind(version.as_str())
        .bind(component)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(true)
    }

    async fn component(
        &self,
        project: &ProjectId,
        version: &VersionId,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        Ok(sqlx::query_scalar(
            "SELECT artifact.component FROM version_artifact artifact
             JOIN version ON (version.project_id, version.id) = (artifact.project_id, artifact.version_id)
             WHERE artifact.version_id = $1::uuid AND version.state = 'active'",
        )
        .bind(version.as_str())
        .fetch_optional(&mut *transaction)
        .await?)
    }

    async fn component_sha256(
        &self,
        work: &mut Work,
        version: &VersionId,
    ) -> Result<Option<String>, StoreError> {
        Ok(sqlx::query_scalar(
            "SELECT encode(sha256, 'hex') FROM version_artifact WHERE version_id = $1::uuid",
        )
        .bind(version.as_str())
        .fetch_optional(work.connection())
        .await?)
    }

    async fn projects_with_work(&self) -> Result<Vec<ProjectId>, StoreError> {
        projects_answered(
            &self.pool,
            "SELECT id::text FROM projects_with_work() AS id ORDER BY 1",
        )
        .await
    }
}
