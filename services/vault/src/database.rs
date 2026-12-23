//! Vault's PostgreSQL: its pool, and the transaction confined to one project by row-level security
//! that every store of keys, sealed credentials and spent tickets works in.

use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Postgres, Transaction};

use crate::ids::ProjectId;

/// Vault's pool: each request holds at most one connection, and only two units call it.
const POOL_SIZE: u32 = 10;

/// A store could not do what it was asked: the database failed, or it holds what vault never
/// writes.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("the database failed: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the database holds a value vault does not know: {0}")]
    Unknown(String),
}

pub async fn connect(url: &str) -> Result<PgPool, StoreError> {
    let options = PgPoolOptions::new().max_connections(POOL_SIZE);
    Ok(options.connect(url).await?)
}

/// A transaction that sees and writes only `project`'s rows: every policy reads the project from
/// `xor.project_id`, which this transaction sets for itself alone.
pub async fn in_project(
    pool: &PgPool,
    project: &ProjectId,
) -> Result<Transaction<'static, Postgres>, StoreError> {
    let mut transaction = pool.begin().await?;
    let confine = sqlx::query("SELECT set_config('xor.project_id', $1, true)");
    confine
        .bind(project.as_str())
        .execute(&mut *transaction)
        .await?;
    Ok(transaction)
}

/// Vault's own database, roles and migrations in a throwaway PostgreSQL 18, for the tests whose
/// names end in `in_postgres`.
#[cfg(test)]
pub mod testing {
    use sqlx::PgPool;
    use testcontainers::{ContainerAsync, GenericImage};

    use super::connect;
    use crate::ids::ProjectId;

    pub const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
    pub const OTHER_PROJECT: &str = "6a2d9c41-3b7e-4f80-a1c5-d2e3f4a5b6c7";

    pub struct Database {
        _container: ContainerAsync<GenericImage>,
        /// The superuser, in vault's database.
        pub admin: PgPool,
        pub app: PgPool,
    }

    pub fn project(text: &str) -> ProjectId {
        ProjectId::parse(text).unwrap()
    }

    /// PostgreSQL 18 in a container that lives as long as the handle, and its address; it logs
    /// that it is ready once on each stream before it accepts connections from outside.
    async fn postgres() -> (ContainerAsync<GenericImage>, String) {
        use testcontainers::ImageExt;
        use testcontainers::core::{IntoContainerPort, WaitFor};
        use testcontainers::runners::AsyncRunner;

        let ready = "database system is ready to accept connections";
        let image = GenericImage::new("postgres", "18-alpine")
            .with_wait_for(WaitFor::message_on_stdout(ready))
            .with_wait_for(WaitFor::message_on_stderr(ready))
            .with_exposed_port(5432.tcp())
            .with_env_var("POSTGRES_PASSWORD", "postgres")
            .with_label(
                "xor.test-owner",
                std::env::var("XOR_TEST_OWNER").unwrap_or_default(),
            );
        let container = image.start().await.unwrap();
        let address = format!(
            "{}:{}",
            container.get_host().await.unwrap(),
            container.get_host_port_ipv4(5432).await.unwrap()
        );
        (container, address)
    }

    pub async fn database() -> Database {
        let (container, address) = postgres().await;
        let url =
            |role: &str, database: &str| format!("postgres://{role}:{role}@{address}/{database}");
        let postgres = connect(&url("postgres", "postgres")).await.unwrap();
        // CREATE DATABASE runs outside a transaction, so each statement goes on its own.
        let roles = include_str!("../database/roles.sql");
        for statement in roles
            .split_inclusive(';')
            .filter(|text| !text.trim().is_empty())
        {
            sqlx::raw_sql(sqlx::AssertSqlSafe(statement))
                .execute(&postgres)
                .await
                .unwrap();
        }
        crate::migrate(&url("xor_vault_migrator", "vault"))
            .await
            .unwrap();
        Database {
            _container: container,
            admin: connect(&url("postgres", "vault")).await.unwrap(),
            app: connect(&url("xor_vault", "vault")).await.unwrap(),
        }
    }
}
