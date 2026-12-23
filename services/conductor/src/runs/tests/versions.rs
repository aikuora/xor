//! The version a run runs: the project's newest active version when its tool call was asked for,
//! kept however many versions follow, handed out with the SHA-256 of the component that version's
//! build kept, read as the run is marked running, which conductor answers for the version.

use std::collections::HashMap;

use serde_json::Value;

use crate::database::testing::{PROJECT, database_before, sha256};
use crate::identity::tests::governed::{ADMIN, component, notes};
use crate::identity::tests::platformed;
use crate::ids::ProjectId;

use super::super::application::hand_out_work;

#[tokio::test]
async fn a_run_asked_under_one_version_uses_that_versions_component_after_a_newer_deploy_in_postgres()
 {
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    let manifest = notes("api.notes.example", "Adds a note.");
    platform.deploy(&manifest).await;
    assert_eq!(platform.approve_newest(&session).await.status, 200);
    assert_eq!(platform.enter(&session, "notes").await.status, 200);
    let first = platform.tool_call("add_note").await.json();
    platform.deploy(&manifest).await;
    let second = platform.tool_call("add_note").await.json();
    let mut handed: HashMap<String, Value> = HashMap::new();
    while let Some(work) = platform.hand_out().await {
        handed.insert(work["run_id"].as_str().unwrap().to_owned(), work);
    }
    let versions: Vec<String> = sqlx::query_scalar("SELECT id::text FROM version ORDER BY number")
        .fetch_all(&platform.database.admin)
        .await
        .unwrap();
    for (asked, version) in [(&first, &versions[0]), (&second, &versions[1])] {
        let work = &handed[asked["id"].as_str().unwrap()];
        let own = component(version);
        let sha256 = sha256(&platform.database.admin, own.as_bytes()).await;
        assert_eq!(work["version_id"], version.as_str(), "{asked}");
        assert_eq!(work["component_sha256"], sha256, "{asked}");
        let answered = platform.version_component(version).await;
        assert_eq!((answered.status, answered.body), (200, own.into_bytes()));
    }
}

/// A run whose component's SHA-256 cannot be read as it is handed out stays queued, with no start
/// recorded and nothing counted, and is handed out with it once it can be read.
#[tokio::test]
async fn a_run_whose_components_sha256_cannot_be_read_stays_queued_and_counts_nothing_in_postgres()
{
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    platform
        .deploy(&notes("api.notes.example", "Adds a note."))
        .await;
    assert_eq!(platform.approve_newest(&session).await.status, 200);
    assert_eq!(platform.enter(&session, "notes").await.status, 200);
    let asked = platform.tool_call("add_note").await.json();
    let admin = &platform.database.admin;
    let usage = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM usage")
            .fetch_one(admin)
            .await
            .unwrap()
    };
    let counted = usage().await;
    sqlx::raw_sql("REVOKE SELECT ON version_artifact FROM xor_conductor")
        .execute(admin)
        .await
        .unwrap();
    let project = ProjectId::parse(&platform.project).unwrap();
    let stores = (
        &platform.platform.runs,
        &platform.platform.deploys,
        &platform.platform,
    );
    assert!(hand_out_work(stores, &project).await.is_err());
    let state: String = sqlx::query_scalar("SELECT state::text FROM run WHERE id = $1::uuid")
        .bind(asked["id"].as_str().unwrap())
        .fetch_one(admin)
        .await
        .unwrap();
    assert_eq!(state, "queued");
    assert_eq!(platform.entries("run.started").await, []);
    assert_eq!(usage().await, counted);
    sqlx::raw_sql("GRANT SELECT ON version_artifact TO xor_conductor")
        .execute(admin)
        .await
        .unwrap();
    let work = platform.hand_out().await.unwrap();
    assert_eq!(work["run_id"], asked["id"]);
    let version = work["version_id"].as_str().unwrap();
    let sha256 = sha256(admin, component(version).as_bytes()).await;
    assert_eq!(work["component_sha256"], sha256);
    assert_eq!(platform.entries("run.started").await.len(), 1);
    assert_eq!(usage().await, counted + 1);
}

/// Inserts, as the superuser, version `number` of the fixture project in `state`, made `ago` before
/// now; its id.
async fn version_made(admin: &sqlx::PgPool, (number, state): (i32, &str), ago: &str) -> String {
    sqlx::query_scalar(
        "INSERT INTO version (project_id, number, state, bundle, created_at)
         VALUES ($1::uuid, $2, $3, '', now() - $4::interval) RETURNING id::text",
    )
    .bind(PROJECT)
    .bind(number)
    .bind(state)
    .bind(ago)
    .fetch_one(admin)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_run_made_before_runs_kept_their_version_names_the_newest_active_one_made_before_it_in_postgres()
 {
    let (database, migrator) = database_before(19).await;
    let admin = &database.admin;
    let first = version_made(admin, (1, "active"), "3 hours").await;
    version_made(admin, (2, "refused"), "150 minutes").await;
    let third = version_made(admin, (3, "active"), "1 hour").await;
    version_made(admin, (4, "building"), "10 minutes").await;
    let run = |ago: &'static str| async move {
        sqlx::query_scalar::<_, String>(
            "INSERT INTO run (project_id, tool, input, state, created_at)
             VALUES ($1::uuid, 'add_note', '{}', 'queued', now() - $2::interval) RETURNING id::text",
        )
        .bind(PROJECT)
        .bind(ago)
        .fetch_one(admin)
        .await
        .unwrap()
    };
    let runs = [
        run("4 hours").await,
        run("2 hours").await,
        run("5 minutes").await,
    ];
    crate::migrate(&migrator).await.unwrap();
    for (made, version) in runs.iter().zip([None, Some(&first), Some(&third)]) {
        let named: Option<String> =
            sqlx::query_scalar("SELECT version_id::text FROM run WHERE id = $1::uuid")
                .bind(made)
                .fetch_one(admin)
                .await
                .unwrap();
        assert_eq!(named.as_ref(), version, "the run {made}");
    }
}
