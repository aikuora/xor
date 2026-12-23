//! Deploy credentials in PostgreSQL: each kept only as the `sha256()` of its random secret, with
//! when it expires and the person it deploys for, when the operator named one.

use sqlx::PgPool;

use crate::database::{StoreError, Work, in_project, random as secret, unknown};
use crate::ids::{DeployCredentialId, PersonId, ProjectId};

use super::super::ports::DeployCredential;

/// Makes, as part of `work`, a credential that deploys `project` for `seconds`, naming `person`.
pub async fn make(
    work: &mut Work,
    (project, seconds): (&ProjectId, i32),
    person: Option<&PersonId>,
) -> Result<DeployCredential, StoreError> {
    let secret = secret(work.connection()).await?;
    let expires_at: String = sqlx::query_scalar(
        "INSERT INTO deploy_credential (project_id, secret_hash, expires_at, person_id)
         VALUES ($1::uuid, sha256(convert_to($2, 'UTF8')), now() + make_interval(secs => $3),
                 $4::uuid)
         RETURNING to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
    )
    .bind(project.as_str())
    .bind(&secret)
    .bind(f64::from(seconds))
    .bind(person.map(PersonId::as_str))
    .fetch_one(work.connection())
    .await?;
    Ok(DeployCredential { secret, expires_at })
}

/// The credential of `project` whose secret is `secret`, while it has not expired: its id, and the
/// person it names, if any.
pub async fn find(
    pool: &PgPool,
    project: &ProjectId,
    secret: &str,
) -> Result<Option<(DeployCredentialId, Option<PersonId>)>, StoreError> {
    let mut transaction = in_project(pool, project).await?;
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT id::text, person_id::text FROM deploy_credential
         WHERE secret_hash = sha256(convert_to($1, 'UTF8')) AND expires_at > now()",
    )
    .bind(secret)
    .fetch_optional(&mut *transaction)
    .await?;
    let Some((id, person)) = row else {
        return Ok(None);
    };
    let id = DeployCredentialId::parse(&id).map_err(|error| unknown(&error.0))?;
    let person = person
        .as_deref()
        .map(PersonId::parse)
        .transpose()
        .map_err(|error| unknown(&error.0))?;
    Ok(Some((id, person)))
}
