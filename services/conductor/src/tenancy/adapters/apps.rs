//! The apps a project trusts, in PostgreSQL, each row inside its project's row-level security. An
//! app's secret is a random value from `gen_random_uuid()`, kept only as its `sha256()`. The unique
//! index on `(issuer, client_id)` covers every project's rows, so a second project's add fails on
//! it without any query reading across projects.

use sqlx::PgPool;

use crate::database::{Hold, StoreError, Work, in_project, unknown};
use crate::ids::{PersonId, ProjectId};

use super::super::domain::{App, AppRefusal, AppSecret};

/// PostgreSQL's code for a unique violation.
const UNIQUE_VIOLATION: &str = "23505";

/// Why `client_id` at `issuer` can be no app of the project: the project does not trust the
/// issuer, or it is the project's own platform client there.
async fn unlistable(
    work: &mut Work,
    (issuer, client_id): (&str, &str),
) -> Result<Option<AppRefusal>, StoreError> {
    let platform: Option<Option<String>> =
        sqlx::query_scalar("SELECT client_id FROM trusted_provider WHERE issuer = $1")
            .bind(issuer)
            .fetch_optional(work.connection())
            .await?;
    Ok(match platform {
        None => Some(AppRefusal::Untrusted),
        Some(Some(own)) if own == client_id => Some(AppRefusal::PlatformClient),
        Some(_) => None,
    })
}

pub async fn add(
    work: &mut Work,
    project: &ProjectId,
    (issuer, client_id): (&str, &str),
    person: &PersonId,
) -> Result<Result<String, AppRefusal>, StoreError> {
    if let Some(refusal) = unlistable(work, (issuer, client_id)).await? {
        return Ok(Err(refusal));
    }
    let secret: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(work.connection())
        .await?;
    sqlx::query("SAVEPOINT app_added")
        .execute(work.connection())
        .await?;
    let added = sqlx::query(
        "INSERT INTO app_client (project_id, issuer, client_id, secret_hash, added_by)
         VALUES ($1::uuid, $2, $3, sha256(convert_to($4, 'UTF8')), $5::uuid)",
    )
    .bind(project.as_str())
    .bind(issuer)
    .bind(client_id)
    .bind(&secret)
    .bind(person.as_str())
    .execute(work.connection())
    .await;
    match added {
        Ok(_) => Ok(Ok(secret)),
        Err(sqlx::Error::Database(error)) if error.code().as_deref() == Some(UNIQUE_VIOLATION) => {
            sqlx::query("ROLLBACK TO SAVEPOINT app_added")
                .execute(work.connection())
                .await?;
            Ok(Err(AppRefusal::Listed))
        }
        Err(error) => Err(error.into()),
    }
}

/// Deletes the app's row once no exchange or check of a token traded through it is under way, and
/// before anything else of the work, so it waits holding nothing else.
pub async fn remove(
    work: &mut Work,
    project: &ProjectId,
    (issuer, client_id): (&str, &str),
) -> Result<bool, StoreError> {
    work.hold_app(project, client_id, Hold::Alone).await?;
    let removed = sqlx::query("DELETE FROM app_client WHERE issuer = $1 AND client_id = $2")
        .bind(issuer)
        .bind(client_id)
        .execute(work.connection())
        .await?
        .rows_affected();
    Ok(removed == 1)
}

pub async fn listed(pool: &PgPool, project: &ProjectId) -> Result<Vec<App>, StoreError> {
    let mut transaction = in_project(pool, project).await?;
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT issuer, client_id, added_by::text,
                to_char(added_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
         FROM app_client ORDER BY issuer, client_id",
    )
    .fetch_all(&mut *transaction)
    .await?;
    transaction.commit().await?;
    rows.into_iter()
        .map(|(issuer, client_id, added_by, added_at)| {
            Ok(App {
                issuer,
                client_id,
                added_by: PersonId::parse(&added_by).map_err(|error| unknown(&error.0))?,
                added_at,
            })
        })
        .collect()
}

pub async fn secrets(
    work: &mut Work,
    project: &ProjectId,
    (client_id, secret): (&str, &str),
) -> Result<Vec<AppSecret>, StoreError> {
    work.hold_app(project, client_id, Hold::Shared).await?;
    let rows: Vec<(String, Vec<u8>, Vec<u8>, i64)> = sqlx::query_as(
        "SELECT issuer, secret_hash, sha256(convert_to($2, 'UTF8')),
                ceil(extract(epoch FROM added_at))::bigint
         FROM app_client WHERE client_id = $1 ORDER BY issuer",
    )
    .bind(client_id)
    .bind(secret)
    .fetch_all(work.connection())
    .await?;
    Ok(rows
        .into_iter()
        .map(|(issuer, kept, presented, added)| AppSecret {
            issuer,
            kept,
            presented,
            added,
        })
        .collect())
}

pub async fn added(
    work: &mut Work,
    project: &ProjectId,
    (issuer, client_id): (&str, &str),
) -> Result<Option<i64>, StoreError> {
    work.hold_app(project, client_id, Hold::Shared).await?;
    Ok(sqlx::query_scalar(
        "SELECT ceil(extract(epoch FROM added_at))::bigint FROM app_client
         WHERE issuer = $1 AND client_id = $2",
    )
    .bind(issuer)
    .bind(client_id)
    .fetch_optional(work.connection())
    .await?)
}
