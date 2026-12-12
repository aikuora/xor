//! Conductor's PostgreSQL: the application's connections, and a transaction confined to one
//! project by row-level security, which every module's store uses.

use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Postgres, Transaction};

use crate::ids::ProjectId;

/// The setting the row-level security policies read the current project from.
const PROJECT_SETTING: &str = "xor.project_id";
const MAX_CONNECTIONS: u32 = 10;

/// A store could not do what it was asked.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the database failed: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the database holds a value the code does not know: {0}")]
    Unknown(String),
}

pub async fn connect(url: &str) -> Result<PgPool, StoreError> {
    Ok(PgPoolOptions::new()
        .max_connections(MAX_CONNECTIONS)
        .connect(url)
        .await?)
}

/// A transaction that sees and writes only `project`'s rows.
pub async fn in_project(
    pool: &PgPool,
    project: &ProjectId,
) -> Result<Transaction<'static, Postgres>, StoreError> {
    let mut transaction = pool.begin().await?;
    sqlx::query("SELECT set_config($1, $2, true)")
        .bind(PROJECT_SETTING)
        .bind(project.as_str())
        .execute(&mut *transaction)
        .await?;
    Ok(transaction)
}
