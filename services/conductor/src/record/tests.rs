//! `record_call` against conductor's own migrations in PostgreSQL 18, as the application role.
//! Each test's name ends in `in_postgres`, so `moon run repo:integration` runs them apart.

use crate::database::testing::{Database, PROJECT, allowed, database, run};
use crate::governance::{Endpoint, Method};
use crate::ids::{ProjectId, RunId};
use crate::platform::without_vault;

use super::application::{RecordError, record_call};

const OTHER_PROJECT: &str = "7a1c3e5f-0000-4000-8000-000000000002";

fn notes(path: &str) -> Endpoint {
    Endpoint {
        connector: "notes".to_owned(),
        name: "create".to_owned(),
        method: Method::Post,
        path: path.to_owned(),
    }
}

async fn record(database: &Database, run: &RunId, endpoint: &Endpoint) -> Result<i64, RecordError> {
    let platform = without_vault(&database.app);
    let project = ProjectId::parse(PROJECT).unwrap();
    record_call(
        (&platform.record, &platform.runs, &platform),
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
    allowed(&database, PROJECT).await;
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
    allowed(&database, PROJECT).await;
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

#[tokio::test]
async fn refuses_a_call_without_a_grant_or_a_live_credential_in_postgres() {
    let database = database().await;
    let running = run(&database, PROJECT, "running").await;
    let outcome = record(&database, &running, &notes("/notes")).await;
    assert!(
        matches!(outcome, Err(RecordError::NotAllowed)),
        "{outcome:?}"
    );
    allowed(&database, PROJECT).await;
    sqlx::query("DELETE FROM connector_credential")
        .execute(&database.admin)
        .await
        .unwrap();
    let outcome = record(&database, &running, &notes("/notes")).await;
    assert!(
        matches!(outcome, Err(RecordError::NotAllowed)),
        "{outcome:?}"
    );
    let entries: i64 = sqlx::query_scalar("SELECT count(*) FROM record_entry")
        .fetch_one(&database.admin)
        .await
        .unwrap();
    assert_eq!(entries, 0);
}
