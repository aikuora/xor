//! Conductor's PostgreSQL: the application's connections, and a transaction confined to one
//! project by row-level security, which every module's store uses.

use sqlx::postgres::PgPoolOptions;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};

use crate::ids::ProjectId;

/// The setting the row-level security policies read the current project from.
const PROJECT_SETTING: &str = "xor.project_id";
/// The nil uuid, which no project has.
const NO_PROJECT: &str = "00000000-0000-0000-0000-000000000000";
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
    confined(pool, project.as_str()).await
}

/// The projects `query` answers, a call of one of the work role's functions, which read across
/// every project, as ids. A pooled connection keeps the project setting an earlier transaction
/// made, as an empty text once that transaction ended, which the projects' isolation policies
/// cannot read as a uuid; the nil uuid makes them match no row, so only the work role's policies
/// apply.
pub async fn projects_answered(
    pool: &PgPool,
    query: &'static str,
) -> Result<Vec<ProjectId>, StoreError> {
    let mut transaction = confined(pool, NO_PROJECT).await?;
    let ids: Vec<String> = sqlx::query_scalar(query)
        .fetch_all(&mut *transaction)
        .await?;
    ids.iter()
        .map(|id| ProjectId::parse(id).map_err(|error| unknown(&error.0)))
        .collect()
}

async fn confined(
    pool: &PgPool,
    project: &str,
) -> Result<Transaction<'static, Postgres>, StoreError> {
    let mut transaction = pool.begin().await?;
    sqlx::query("SELECT set_config($1, $2, true)")
        .bind(PROJECT_SETTING)
        .bind(project)
        .execute(&mut *transaction)
        .await?;
    Ok(transaction)
}

/// Writes of several modules that commit together or not at all: one transaction confined to a
/// project, begun by a store and handed through each module's ports, so each module still writes
/// only its own rows. Dropped without `commit`, it writes nothing and lets go of what it holds.
pub struct Work {
    transaction: Transaction<'static, Postgres>,
}

/// How a work holds a connector's calls: shared by a call being recorded, so calls never wait on
/// each other, and alone by what ends or replaces what allows them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    Shared,
    Alone,
}

/// The lock of one connector's calls, or one model provider's, in a project, held until the
/// transaction ends. Two whose names hash alike only wait on each other, which changes no outcome.
const CALLS_SHARED: &str =
    "SELECT pg_advisory_xact_lock_shared(hashtext($3), hashtext($1 || '/' || $2))";
const CALLS_ALONE: &str = "SELECT pg_advisory_xact_lock(hashtext($3), hashtext($1 || '/' || $2))";
/// Whose calls a lock holds: a connector's, or a model provider's, which may share its name.
const CONNECTOR_CALLS: &str = "xor.calls";
const MODEL_CALLS: &str = "xor.model_calls";

impl Work {
    pub async fn begin(pool: &PgPool, project: &ProjectId) -> Result<Self, StoreError> {
        Ok(Self {
            transaction: in_project(pool, project).await?,
        })
    }

    /// Where a store writes its part of the work.
    pub fn connection(&mut self) -> &mut PgConnection {
        &mut self.transaction
    }

    /// Holds `connector`'s calls in `project` until the work ends. A call is recorded only while
    /// its work holds them shared, and a revocation or an entry holds them alone, so each call is
    /// recorded wholly before or wholly after each of them, never across.
    pub async fn hold(
        &mut self,
        project: &ProjectId,
        connector: &str,
        hold: Hold,
    ) -> Result<(), StoreError> {
        self.lock((CONNECTOR_CALLS, project, connector), hold).await
    }

    /// Holds the calls of the declared model provider `name` in `project` until the work ends, as
    /// `hold` does a connector's: a model call is recorded only while its work holds them shared,
    /// and an entry or a revocation of the provider's key holds them alone.
    pub async fn hold_model(
        &mut self,
        project: &ProjectId,
        name: &str,
        hold: Hold,
    ) -> Result<(), StoreError> {
        self.lock((MODEL_CALLS, project, name), hold).await
    }

    async fn lock(
        &mut self,
        (whose, project, name): (&str, &ProjectId, &str),
        hold: Hold,
    ) -> Result<(), StoreError> {
        let lock = match hold {
            Hold::Shared => CALLS_SHARED,
            Hold::Alone => CALLS_ALONE,
        };
        sqlx::query(lock)
            .bind(project.as_str())
            .bind(name)
            .bind(whose)
            .execute(&mut *self.transaction)
            .await?;
        Ok(())
    }

    pub async fn commit(self) -> Result<(), StoreError> {
        Ok(self.transaction.commit().await?)
    }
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

    /// Lets every other future of the test run until `ready` holds.
    pub async fn until(ready: impl Fn() -> bool) {
        while !ready() {
            tokio::task::yield_now().await;
        }
    }

    /// Returns once a transaction waits for a connector's calls that another holds, or once `done`
    /// holds, as it does when none ever waits.
    pub async fn until_one_waits(database: &Database, done: impl Fn() -> bool) {
        while !done() {
            let waits: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_locks WHERE locktype = 'advisory' AND NOT granted)",
            )
            .fetch_one(&database.admin)
            .await
            .unwrap();
            if waits {
                return;
            }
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
