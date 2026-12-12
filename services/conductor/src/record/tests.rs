//! `record_call` against conductor's own migrations in PostgreSQL 18, as the application role.
//! Each test's name ends in `in_postgres`, so `moon run repo:integration` runs them apart.

use sqlx::PgPool;
use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};

use crate::database::connect;
use crate::governance::{Endpoint, Method};
use crate::ids::{ProjectId, RunId};
use crate::runs::PgRuns;

use super::adapters::postgres::PgRecord;
use super::application::{RecordError, record_call};

const READY: &str = "database system is ready to accept connections";
const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const OTHER_PROJECT: &str = "7a1c3e5f-0000-4000-8000-000000000002";

struct Database {
    _container: ContainerAsync<GenericImage>,
    admin: PgPool,
    app: PgPool,
}

async fn database() -> Database {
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
    sqlx::raw_sql(include_str!("../../database/roles.sql"))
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
async fn run(database: &Database, project: &str, state: &str) -> RunId {
    let id: String = sqlx::query_scalar(
        "INSERT INTO run (project_id, tool, input, connector, method, path, state)
         VALUES ($1::uuid, 'add_note', '{}', 'notes', 'POST', '/notes', $2) RETURNING id::text",
    )
    .bind(project)
    .bind(state)
    .fetch_one(&database.admin)
    .await
    .unwrap();
    RunId::parse(&id).unwrap()
}

fn notes(path: &str) -> Endpoint {
    Endpoint {
        connector: "notes".to_owned(),
        method: Method::Post,
        path: path.to_owned(),
    }
}

async fn record(database: &Database, run: &RunId, endpoint: &Endpoint) -> Result<i64, RecordError> {
    let store = PgRecord::new(database.app.clone());
    let runs = PgRuns::new(database.app.clone());
    let project = ProjectId::parse(PROJECT).unwrap();
    record_call(
        &store,
        &runs,
        &project,
        run,
        (endpoint, "{\"text\":\"hello\"}"),
    )
    .await
}

async fn external_calls(database: &Database) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM record_entry WHERE kind = 'external_call'")
        .fetch_one(&database.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn records_the_running_runs_own_call_in_postgres() {
    let database = database().await;
    let running = run(&database, PROJECT, "running").await;
    let entry = record(&database, &running, &notes("/notes")).await.unwrap();
    assert!(entry >= 1);
    let body: String = sqlx::query_scalar(
        "SELECT c.body FROM record_entry e JOIN record_content c ON c.id = e.content_id
         WHERE e.id = $1 AND e.run_id::text = $2 AND e.path = '/notes'",
    )
    .bind(entry)
    .bind(running.as_str())
    .fetch_one(&database.admin)
    .await
    .unwrap();
    assert_eq!(body, "{\"text\":\"hello\"}");
}

#[tokio::test]
async fn refuses_any_other_call_in_postgres() {
    let database = database().await;
    let running = run(&database, PROJECT, "running").await;
    let queued = run(&database, PROJECT, "queued").await;
    let finished = run(&database, PROJECT, "succeeded").await;
    let elsewhere = run(&database, OTHER_PROJECT, "running").await;
    let refused = [
        (&running, notes("/notes/1")),
        (&queued, notes("/notes")),
        (&finished, notes("/notes")),
        (&elsewhere, notes("/notes")),
    ];
    for (run, endpoint) in refused {
        let outcome = record(&database, run, &endpoint).await;
        assert!(
            matches!(outcome, Err(RecordError::NotItsCall)),
            "{run} {endpoint:?}: {outcome:?}"
        );
    }
    assert_eq!(external_calls(&database).await, 0);
}
