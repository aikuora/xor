//! Conductor's PostgreSQL: the application's connections, and a transaction confined to one
//! project by row-level security, which every module's store uses.

use sqlx::postgres::PgPoolOptions;
use sqlx::{PgConnection, PgPool, Postgres, Transaction};

use crate::ids::{PersonId, ProjectId};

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
/// only its own rows. Dropped without `commit`, it writes nothing, but lets go of what it holds only
/// once its connection is used again, maybe after its caller answered; `abandon` lets go at once.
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
/// Whose calls a lock holds: a connector's, or a model provider's, which may share its name; or
/// the tokens traded through an app, by its client id.
const CONNECTOR_CALLS: &str = "xor.calls";
const MODEL_CALLS: &str = "xor.model_calls";
const APP_TOKENS: &str = "xor.app_tokens";
/// The refusals recorded for one person, counted against their cap.
const REFUSALS: &str = "xor.refusals";

impl Work {
    pub async fn begin(pool: &PgPool, project: &ProjectId) -> Result<Self, StoreError> {
        let transaction = in_project(pool, project).await?;
        Ok(Self { transaction })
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

    /// Holds the tokens traded through the app `client_id` in `project`, at any of its issuers,
    /// until the work ends: an exchange or a token's check holds them shared, and removing the app
    /// alone, so each exchange and each check is judged wholly before or after a removal.
    pub async fn hold_app(
        &mut self,
        project: &ProjectId,
        client_id: &str,
        hold: Hold,
    ) -> Result<(), StoreError> {
        self.lock((APP_TOKENS, project, client_id), hold).await
    }

    /// Holds `person`'s refusals in `project` alone until the work ends, so a refusal is counted
    /// against their cap and recorded in one step, however many come at once.
    pub async fn hold_refusals(
        &mut self,
        project: &ProjectId,
        person: &PersonId,
    ) -> Result<(), StoreError> {
        self.lock((REFUSALS, project, person.as_str()), Hold::Alone)
            .await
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

    pub async fn abandon(self) -> Result<(), StoreError> {
        Ok(self.transaction.rollback().await?)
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

    use crate::ids::{RunId, StepId};

    use super::connect;

    const READY: &str = "database system is ready to accept connections";
    pub const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

    pub struct Database {
        _container: ContainerAsync<GenericImage>,
        pub admin: PgPool,
        pub app: PgPool,
    }

    pub async fn database() -> Database {
        let (database, migrator) = started().await;
        crate::migrate(&migrator).await.unwrap();
        database
    }

    /// A database with conductor's migrations run only up to `version`, and the migration role's
    /// URL, to run the rest with `crate::migrate`.
    pub async fn database_before(version: i64) -> (Database, String) {
        let (database, migrator) = started().await;
        let pool = connect(&migrator).await.unwrap();
        sqlx::migrate!("./migrations")
            .run_to(version, &pool)
            .await
            .unwrap();
        (database, migrator)
    }

    /// A PostgreSQL 18 with conductor's roles and no migration run, and the migration role's URL.
    async fn started() -> (Database, String) {
        for _ in 1..STARTS {
            if let Some(started) = reached().await {
                return started;
            }
        }
        reached().await.unwrap()
    }

    /// Colima forwards a container's port to the host some time after PostgreSQL is ready inside
    /// it, and a host port it picks may already answer something else; a container whose port
    /// still does not answer as PostgreSQL after `ANSWERS` tries is replaced by another.
    const STARTS: u32 = 3;
    const ANSWERS: u32 = 20;

    /// A started PostgreSQL, once its host port answers as PostgreSQL.
    async fn reached() -> Option<(Database, String)> {
        let container = GenericImage::new("postgres", "18-alpine")
            .with_exposed_port(5432.tcp())
            .with_wait_for(WaitFor::message_on_stdout(READY))
            .with_wait_for(WaitFor::message_on_stderr(READY))
            .with_env_var("POSTGRES_PASSWORD", "postgres")
            .with_label(
                "xor.test-owner",
                std::env::var("XOR_TEST_OWNER").unwrap_or_default(),
            )
            .start()
            .await
            .unwrap();
        let host = container.get_host().await.unwrap();
        let port = container.get_host_port_ipv4(5432).await.unwrap();
        let url = |role: &str| format!("postgres://{role}:{role}@{host}:{port}/postgres");
        let mut answered = connect(&url("postgres")).await;
        for _ in 1..ANSWERS {
            if answered.is_ok() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            answered = connect(&url("postgres")).await;
        }
        let admin = answered.ok()?;
        sqlx::raw_sql(include_str!("../database/roles.sql"))
            .execute(&admin)
            .await
            .unwrap();
        let app = connect(&url("xor_conductor")).await.unwrap();
        let database = Database {
            _container: container,
            admin,
            app,
        };
        Some((database, url("xor_migrator")))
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

    /// Returns once at least `waiting` transactions wait for a row others hold, or once `done`
    /// holds, as it does when they never wait.
    pub async fn until_waiting_for_rows(
        database: &Database,
        waiting: i64,
        done: impl Fn() -> bool,
    ) {
        while !done() {
            let waits: i64 = sqlx::query_scalar(
                "SELECT count(DISTINCT pid) FROM pg_locks
                 WHERE locktype = 'transactionid' AND NOT granted",
            )
            .fetch_one(&database.admin)
            .await
            .unwrap();
            if waits >= waiting {
                return;
            }
        }
    }

    /// The SHA-256 of `bytes`, in lowercase hexadecimal, as PostgreSQL computes it.
    pub async fn sha256(pool: &PgPool, bytes: &[u8]) -> String {
        sqlx::query_scalar("SELECT encode(sha256($1), 'hex')")
            .bind(bytes)
            .fetch_one(pool)
            .await
            .unwrap()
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

    /// The step of `run` of `project` at sequence 1, in `state`: the call to `POST /notes` on
    /// `notes` with the facts every test sends, inserted as the superuser.
    pub async fn step(database: &Database, (project, run): (&str, &RunId), state: &str) -> StepId {
        let id: String = sqlx::query_scalar(
            "INSERT INTO step
                 (project_id, run_id, sequence, connector, endpoint, method, path, facts, decision,
                  state)
             VALUES ($1::uuid, $2::uuid, 1, 'notes', 'create', 'POST', '/notes',
                     '{\"text\":\"hello\"}', 'send', $3)
             RETURNING id::text",
        )
        .bind(project)
        .bind(run.as_str())
        .bind(state)
        .fetch_one(&database.admin)
        .await
        .unwrap();
        StepId::parse(&id).unwrap()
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
