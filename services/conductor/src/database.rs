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

/// A new random secret, made by PostgreSQL.
pub async fn random(
    transaction: &mut Transaction<'static, Postgres>,
) -> Result<String, StoreError> {
    Ok(sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&mut **transaction)
        .await?)
}

/// A value read from the store that is not what it must be, named, shortened.
pub fn unknown(what: &str) -> StoreError {
    StoreError::Unknown(what.chars().take(64).collect())
}

/// Conductor's own migrations in a throwaway PostgreSQL 18, for the tests whose names end in
/// `in_postgres`.
#[cfg(test)]
pub mod testing {
    use sqlx::PgPool;
    use testcontainers::core::{IntoContainerPort, WaitFor};
    use testcontainers::runners::AsyncRunner;
    use testcontainers::{ContainerAsync, GenericImage, ImageExt};

    use crate::ids::RunId;

    use super::connect;

    const READY: &str = "database system is ready to accept connections";
    pub const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

    pub struct Database {
        _container: ContainerAsync<GenericImage>,
        pub admin: PgPool,
        pub app: PgPool,
    }

    pub async fn database() -> Database {
        let container = GenericImage::new("postgres", "18-alpine")
            .with_exposed_port(5432.tcp())
            .with_wait_for(WaitFor::message_on_stdout(READY))
            .with_wait_for(WaitFor::message_on_stderr(READY))
            .with_env_var("POSTGRES_PASSWORD", "postgres")
            .start()
            .await
            .unwrap();
        let host = container.get_host().await.unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();
        let url = |role: &str| format!("postgres://{role}:{role}@{host}:{port}/postgres");
        let admin = connect(&url("postgres")).await.unwrap();
        sqlx::raw_sql(include_str!("../database/roles.sql"))
            .execute(&admin)
            .await
            .unwrap();
        crate::migrate(&url("xor_migrator")).await.unwrap();
        let app = connect(&url("xor_conductor")).await.unwrap();
        Database {
            _container: container,
            admin,
            app,
        }
    }

    /// A run of `project` in `state`, calling `POST /notes` on `notes`, inserted as the superuser.
    pub async fn run(database: &Database, project: &str, state: &str) -> RunId {
        let id: String = sqlx::query_scalar(
            "INSERT INTO run (project_id, tool, input, connector, endpoint, method, path, state)
             VALUES ($1::uuid, 'add_note', '{}', 'notes', 'create', 'POST', '/notes', $2) RETURNING id::text",
        )
        .bind(project)
        .bind(state)
        .fetch_one(&database.admin)
        .await
        .unwrap();
        RunId::parse(&id).unwrap()
    }

    /// The walking skeleton's fixture for `project`, inserted as the superuser: a Grant of
    /// `add_note` for `notes.create` kept without values, which applies while the project has no
    /// version, and a live credential of `notes` no one entered through console.
    pub async fn allowed(database: &Database, project: &str) {
        sqlx::query(
            "INSERT INTO tool_grant (project_id, tool, connector, endpoint, method, path, effect)
             VALUES ($1::uuid, 'add_note', 'notes', 'create', 'POST', '/notes', 'write')",
        )
        .bind(project)
        .execute(&database.admin)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO connector_credential (project_id, connector) VALUES ($1::uuid, 'notes')",
        )
        .bind(project)
        .execute(&database.admin)
        .await
        .unwrap();
    }
}
