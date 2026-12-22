use std::path::Path;

use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{AssertSqlSafe, PgPool};
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};

use crate::error::CheckError;

use super::params::Params;

/// PostgreSQL 18, the version the standards fix.
const IMAGE: &str = "postgres";
const IMAGE_TAG: &str = "18-alpine";
/// The image logs this once from the server that initializes the database, on its standard
/// output, and once from the server that stays, on its standard error.
const READY: &str = "database system is ready to accept connections";
const POSTGRES_PORT: u16 = 5432;
/// The image's own superuser, and the password of every role of a container that lives only for
/// one check.
pub const SUPERUSER: &str = "postgres";
const THROWAWAY_PASSWORD: &str = "postgres";
/// Colima forwards a container's port to the host some time after PostgreSQL is ready inside it,
/// and a host port it picks may already answer something else: the port is tried `ANSWERS` times
/// `RETRY` apart, and a container whose port never answers as PostgreSQL is replaced, up to
/// `STARTS` containers.
const ANSWERS: u32 = 20;
const RETRY: std::time::Duration = std::time::Duration::from_millis(250);
const STARTS: u32 = 3;

/// How a statement tried as some role ended.
pub enum Outcome {
    /// PostgreSQL raised an error, with its message.
    Refused(String),
    /// It ran and touched this many rows.
    Affected(u64),
}

/// A throwaway PostgreSQL with the unit's roles, removed when dropped.
pub struct Database {
    _container: ContainerAsync<GenericImage>,
    host: String,
    port: u16,
    pub admin: PgPool,
}

impl Database {
    pub async fn start(params: &Params) -> Result<Self, CheckError> {
        let mut started = Self::reached().await;
        for _ in 1..STARTS {
            if started.is_ok() {
                break;
            }
            started = Self::reached().await;
        }
        let database = started?;
        database.create_roles(params).await?;
        Ok(database)
    }

    /// A started PostgreSQL, once its host port answers as PostgreSQL.
    async fn reached() -> Result<Self, CheckError> {
        let container = GenericImage::new(IMAGE, IMAGE_TAG)
            .with_exposed_port(POSTGRES_PORT.tcp())
            .with_wait_for(WaitFor::message_on_stdout(READY))
            .with_wait_for(WaitFor::message_on_stderr(READY))
            .with_env_var("POSTGRES_PASSWORD", THROWAWAY_PASSWORD)
            .with_label(
                "xor.test-owner",
                std::env::var("XOR_TEST_OWNER").unwrap_or_default(),
            )
            .start()
            .await
            .map_err(database_failed)?;
        let host = container
            .get_host()
            .await
            .map_err(database_failed)?
            .to_string();
        let port = container
            .get_host_port_ipv4(POSTGRES_PORT)
            .await
            .map_err(database_failed)?;
        let mut answered = connect(&host, port, SUPERUSER, THROWAWAY_PASSWORD).await;
        for _ in 1..ANSWERS {
            if answered.is_ok() {
                break;
            }
            tokio::time::sleep(RETRY).await;
            answered = connect(&host, port, SUPERUSER, THROWAWAY_PASSWORD).await;
        }
        Ok(Self {
            _container: container,
            host,
            port,
            admin: answered?,
        })
    }

    /// Runs the migrations with sqlx's migrator, connected as the migration role.
    pub async fn migrate(&self, folder: &Path, migration_role: &str) -> Result<(), CheckError> {
        let migrator = sqlx::migrate::Migrator::new(folder)
            .await
            .map_err(|error| CheckError::InvalidConfig {
                path: folder.display().to_string(),
                detail: error.to_string(),
            })?;
        let pool = connect(&self.host, self.port, migration_role, THROWAWAY_PASSWORD).await?;
        migrator
            .run(&pool)
            .await
            .map_err(|error| CheckError::InvalidConfig {
                path: folder.display().to_string(),
                detail: format!("the migrations fail: {error}"),
            })
    }

    /// Runs `statement` as `role`, with the given settings, in a transaction that is always rolled
    /// back, so a statement that should have been refused changes nothing for the next one.
    pub async fn try_as(
        &self,
        role: &str,
        settings: &[(&str, &str)],
        statement: &str,
    ) -> Result<Outcome, CheckError> {
        let mut transaction = self.admin.begin().await.map_err(database_failed)?;
        sqlx::query(AssertSqlSafe(format!("SET LOCAL ROLE {role}")))
            .execute(&mut *transaction)
            .await
            .map_err(database_failed)?;
        for (name, value) in settings {
            sqlx::query("SELECT set_config($1, $2, true)")
                .bind(*name)
                .bind(*value)
                .execute(&mut *transaction)
                .await
                .map_err(database_failed)?;
        }
        let outcome = match sqlx::query(AssertSqlSafe(statement.to_owned()))
            .execute(&mut *transaction)
            .await
        {
            Ok(result) => Outcome::Affected(result.rows_affected()),
            Err(error) => Outcome::Refused(error.to_string()),
        };
        transaction.rollback().await.map_err(database_failed)?;
        Ok(outcome)
    }

    /// Runs a statement as the superuser.
    pub async fn execute(&self, statement: &str) -> Result<(), CheckError> {
        sqlx::query(AssertSqlSafe(statement.to_owned()))
            .execute(&self.admin)
            .await
            .map(drop)
            .map_err(database_failed)
    }

    /// The migration role is a superuser here, so the check judges whatever the migrations do,
    /// grants only a privileged migrator could make included, instead of relying on the limits of
    /// the role a real migration task runs as. Every other role starts with no privilege.
    async fn create_roles(&self, params: &Params) -> Result<(), CheckError> {
        for role in params.roles() {
            let attributes = if role == params.migration_role {
                "SUPERUSER"
            } else {
                "NOSUPERUSER NOBYPASSRLS"
            };
            let statement =
                format!("CREATE ROLE {role} LOGIN PASSWORD '{THROWAWAY_PASSWORD}' {attributes}");
            self.execute(&statement).await?;
        }
        Ok(())
    }
}

async fn connect(host: &str, port: u16, user: &str, password: &str) -> Result<PgPool, CheckError> {
    let options = PgConnectOptions::new()
        .host(host)
        .port(port)
        .username(user)
        .password(password)
        .database("postgres");
    PgPoolOptions::new()
        .max_connections(2)
        .connect_with(options)
        .await
        .map_err(database_failed)
}

pub fn database_failed(error: impl std::fmt::Display) -> CheckError {
    CheckError::Database(error.to_string())
}
