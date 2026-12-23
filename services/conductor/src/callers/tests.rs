//! The internal listener's door, as `conductor serve` serves it: every route answers only its own
//! caller, before it reads the request or reaches the store, and every refusal is one the
//! contracts declare. One project's process attacking another's routes in PostgreSQL is in
//! `deploys`' tests.

use schema::{Operation, Served};
use serde_json::{Value, json};

use crate::database::testing::PROJECT;
use crate::{internal_api, platform};

use super::testing::{EGRESS_KEY, SANDBOX_KEY, project_key};

const WORK: &str = "internal/work.openapi.json";
const RECORD: &str = "internal/record.openapi.json";
/// Another project of the platform.
const OTHER: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
/// A well-formed id that names nothing.
const NOTHING: &str = "7a1c3e5f-0000-4000-8000-0000000000ff";

const fn operation<'a>(contract: &'a str, method: &'a str, path: &'a str) -> Operation<'a> {
    Operation {
        contract,
        method,
        path,
    }
}

/// Each route of one project, with the values of its path in `PROJECT`, and whether it takes a
/// body.
const PROJECT_ROUTES: [(Operation, &[&str], bool); 6] = [
    (
        operation(WORK, "POST", "/internal/v1/projects/{project_id}/work"),
        &[PROJECT],
        false,
    ),
    (
        operation(
            WORK,
            "POST",
            "/internal/v1/projects/{project_id}/runs/{run_id}/calls",
        ),
        &[PROJECT, NOTHING],
        true,
    ),
    (
        operation(
            WORK,
            "POST",
            "/internal/v1/projects/{project_id}/runs/{run_id}/result",
        ),
        &[PROJECT, NOTHING],
        true,
    ),
    (
        operation(
            WORK,
            "GET",
            "/internal/v1/projects/{project_id}/builds/next",
        ),
        &[PROJECT],
        false,
    ),
    (
        operation(
            WORK,
            "POST",
            "/internal/v1/projects/{project_id}/builds/{version_id}",
        ),
        &[PROJECT, NOTHING],
        true,
    ),
    (
        operation(
            WORK,
            "GET",
            "/internal/v1/projects/{project_id}/versions/{version_id}/component",
        ),
        &[PROJECT, NOTHING],
        false,
    ),
];
const KEEP: Operation = operation(
    WORK,
    "PUT",
    "/internal/v1/projects/{project_id}/builds/{version_id}/component",
);
const PROJECTS_WITH_WORK: Operation = operation(WORK, "GET", "/internal/v1/work/projects");
const RECORD_ROUTES: [(Operation, &[&str]); 3] = [
    (operation(RECORD, "POST", "/internal/v1/records"), &[]),
    (operation(RECORD, "POST", "/internal/v1/model-calls"), &[]),
    (
        operation(RECORD, "POST", "/internal/v1/records/{entry_id}/outcome"),
        &["1"],
    ),
];
/// Keys that are no caller's: none, one never made, and `conductor`'s own key to `vault`.
const UNKNOWN: [Option<&str>; 3] = [None, Some("nope"), Some("conductor-vault-key")];

/// The internal APIs over a store that is never reached, asked with no key but the one each call
/// names.
async fn door() -> Served {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://nobody@127.0.0.1:1/none")
        .unwrap();
    Served::start(internal_api(platform::without_vault(&pool)))
        .await
        .unwrap()
}

/// The status `operation` answers with `values` and `key`.
async fn asked(
    door: &Served,
    (operation, values, body): (&Operation<'_>, &[&str], bool),
    key: Option<&str>,
) -> u16 {
    let body = body.then(|| json!({}));
    door.call_as(operation, values, key, body.as_ref())
        .await
        .unwrap()
        .status
}

#[tokio::test]
async fn a_project_s_routes_refuse_every_key_but_that_project_s_own() {
    let door = door().await;
    let other_project = project_key(OTHER);
    for (operation, values, body) in &PROJECT_ROUTES {
        let route = (operation, *values, *body);
        for key in UNKNOWN {
            assert_eq!(asked(&door, route, key).await, 401, "{key:?}");
        }
        for key in [SANDBOX_KEY, EGRESS_KEY, other_project.as_str()] {
            let status = asked(&door, route, Some(key)).await;
            assert_eq!(status, 403, "{} with {key}", operation.path);
        }
    }
    let component = || b"\0asm".to_vec();
    let put = |door: Served| async move {
        door.put(&KEEP, &[PROJECT, NOTHING], "application/wasm", component())
            .await
            .unwrap()
            .status
    };
    assert_eq!(put(door).await, 401);
    for key in [SANDBOX_KEY, EGRESS_KEY, other_project.as_str()] {
        assert_eq!(put(self::door().await.with_key(key)).await, 403, "{key}");
    }
}

#[tokio::test]
async fn the_list_of_projects_with_work_answers_only_sandbox_s_main_process() {
    let door = door().await;
    let route = (&PROJECTS_WITH_WORK, &[] as &[&str], false);
    for key in UNKNOWN {
        assert_eq!(asked(&door, route, key).await, 401, "{key:?}");
    }
    for key in [EGRESS_KEY.to_owned(), project_key(PROJECT)] {
        assert_eq!(asked(&door, route, Some(&key)).await, 403, "{key}");
    }
}

#[tokio::test]
async fn the_record_routes_answer_only_egress() {
    let door = door().await;
    for (operation, values) in &RECORD_ROUTES {
        let route = (operation, *values, true);
        for key in UNKNOWN {
            assert_eq!(asked(&door, route, key).await, 401, "{key:?}");
        }
        for key in [SANDBOX_KEY.to_owned(), project_key(PROJECT)] {
            let status = asked(&door, route, Some(&key)).await;
            assert_eq!(status, 403, "{} with {key}", operation.path);
        }
    }
}

#[tokio::test]
async fn a_key_is_checked_before_the_body_is_read() {
    let door = door().await;
    let (operation, values) = &RECORD_ROUTES[0];
    let not_json: Value = json!("not a record");
    let answer = door
        .call_as(operation, values, None, Some(&not_json))
        .await
        .unwrap();
    assert_eq!(answer.status, 401);
}
