//! conductor's documents are the committed contracts, and every answer its served routes give is
//! one they declare. Answers that need the store run against conductor's own migrations in
//! PostgreSQL 18, in tests whose names end in `in_postgres`; the others reach no store.

use schema::{Operation, Served, committed};
use serde_json::{Value, json};

use crate::database::testing::{Database, PROJECT, allowed, database, run};
use crate::platform::{self, Platform};
use crate::{internal_api, platform_api};

use super::{deploy, operation, platform, record, work};

const PLATFORM: &str = "external/platform.openapi.json";
const WORK: &str = "internal/work.openapi.json";
const RECORD: &str = "internal/record.openapi.json";
const OPERATION: &str = "external/operation.openapi.json";
const DEPLOY: &str = "external/deploy.openapi.json";

const REQUEST_TOOL_CALL: Operation = Operation {
    contract: PLATFORM,
    method: "POST",
    path: "/v1/projects/{project_id}/tool-calls",
};
const READ_TOOL_CALL: Operation = Operation {
    contract: PLATFORM,
    method: "GET",
    path: "/v1/projects/{project_id}/tool-calls/{tool_call_id}",
};
const APPROVE: Operation = Operation {
    contract: PLATFORM,
    method: "POST",
    path: "/v1/projects/{project_id}/approvals/{approval_id}/approve",
};
const HAND_OUT_WORK: Operation = Operation {
    contract: WORK,
    method: "POST",
    path: "/internal/v1/projects/{project_id}/work",
};
const FINISH_RUN: Operation = Operation {
    contract: WORK,
    method: "POST",
    path: "/internal/v1/projects/{project_id}/runs/{run_id}/result",
};
const ASK_CALL: Operation = Operation {
    contract: WORK,
    method: "POST",
    path: "/internal/v1/projects/{project_id}/runs/{run_id}/calls",
};
const RECORD_CALL: Operation = Operation {
    contract: RECORD,
    method: "POST",
    path: "/internal/v1/records",
};
const RECORD_MODEL_CALL: Operation = Operation {
    contract: RECORD,
    method: "POST",
    path: "/internal/v1/model-calls",
};
const RECORD_OUTCOME: Operation = Operation {
    contract: RECORD,
    method: "POST",
    path: "/internal/v1/records/{entry_id}/outcome",
};

/// A well-formed id that names nothing.
const NOTHING: &str = "7a1c3e5f-0000-4000-8000-0000000000ff";

#[test]
fn its_documents_are_committed() {
    for (file, routes) in [
        (PLATFORM, platform()),
        (OPERATION, operation()),
        (DEPLOY, deploy()),
        (WORK, work()),
        (RECORD, record()),
    ] {
        let document = routes.into_openapi().to_pretty_json().unwrap();
        committed(file, &document).unwrap();
    }
    committed(
        "external/project.schema.json",
        &crate::deploys::project_schema(),
    )
    .unwrap();
}

/// The platform API and the internal APIs, served as `conductor serve` serves them.
async fn serve(platform: Platform) -> (Served, Served) {
    let public = Served::start(platform_api(platform.clone())).await.unwrap();
    let internal = Served::start(internal_api(platform)).await.unwrap();
    (public, internal)
}

/// Stores that are never reached: every answer below comes before a query.
async fn without_store() -> (Served, Served) {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://nobody@127.0.0.1:1/none")
        .unwrap();
    serve(platform::without_vault(&pool)).await
}

async fn status(
    api: &Served,
    operation: &Operation<'_>,
    values: &[&str],
    body: Option<Value>,
) -> u16 {
    api.call(operation, values, body.as_ref())
        .await
        .unwrap()
        .status
}

fn tool_call(tool: &str, input: &Value) -> Value {
    json!({"tool": tool, "input": input})
}

/// The call of `run` to the notes connector's one endpoint.
fn notes_call(run: &str) -> Value {
    json!({
        "request": {
            "project_id": PROJECT,
            "run_id": run,
            "sequence": 1,
            "connector": "notes",
            "endpoint": "create",
            "method": "POST",
            "path": "/notes"
        },
        "body": "{\"text\":\"hello\"}"
    })
}

fn result(outcome: &str) -> Value {
    json!({"outcome": outcome, "output": "{\"id\":1}", "startup_micros": 1830})
}

#[tokio::test]
async fn tool_call_refusals_are_declared() {
    let (platform, _) = without_store().await;
    let hello = tool_call("add_note", &json!({"text": "hello"}));
    let not_an_object = tool_call("add_note", &json!("hello"));
    assert_eq!(
        status(&platform, &REQUEST_TOOL_CALL, &["nope"], Some(hello)).await,
        404
    );
    assert_eq!(
        status(
            &platform,
            &REQUEST_TOOL_CALL,
            &[PROJECT],
            Some(not_an_object)
        )
        .await,
        400
    );
    assert_eq!(
        status(&platform, &READ_TOOL_CALL, &[PROJECT, "nope"], None).await,
        404
    );
    assert_eq!(
        status(&platform, &APPROVE, &[PROJECT, "nope"], None).await,
        404
    );
}

#[tokio::test]
async fn work_and_record_refusals_are_declared() {
    let (_, internal) = without_store().await;
    assert_eq!(
        status(&internal, &HAND_OUT_WORK, &["nope"], None).await,
        404
    );
    let unknown = Some(result("unknown"));
    assert_eq!(
        status(&internal, &FINISH_RUN, &[PROJECT, NOTHING], unknown).await,
        400
    );
    let succeeded = Some(result("succeeded"));
    assert_eq!(
        status(&internal, &FINISH_RUN, &[PROJECT, "nope"], succeeded).await,
        409
    );
    let malformed = Some(notes_call("nope"));
    assert_eq!(status(&internal, &RECORD_CALL, &[], malformed).await, 409);
    let asked = Some(asked_call(1, "notes.create"));
    assert_eq!(
        status(&internal, &ASK_CALL, &[PROJECT, "nope"], asked).await,
        404
    );
    let long = Some(asked_call(1, &"n".repeat(130)));
    assert_eq!(
        status(&internal, &ASK_CALL, &[PROJECT, NOTHING], long).await,
        400
    );
}

/// The call of `sequence` to `endpoint` a run asks for.
fn asked_call(sequence: u32, endpoint: &str) -> Value {
    json!({"sequence": sequence, "endpoint": endpoint, "body": "{\"text\":\"hello\"}"})
}

/// An answer of the model that chose the tool `tool`, for the project `project`.
fn answer_choosing(project: &str, tool: &str) -> Value {
    json!({"project_id": project, "model_call": {"answered": {
        "text": "", "choices": [{"id": "toolu_1", "tool": tool, "input": {}}],
        "replay": {}, "finish": "tool_calls", "usage": {}
    }}})
}

#[tokio::test]
async fn model_call_and_outcome_refusals_are_declared() {
    let (_, internal) = without_store().await;
    let call = json!({
        "project_id": PROJECT, "session_id": NOTHING, "session_step": "t1/a1",
        "agent": "assistant", "provider": {"name": "anthropic", "kind": "anthropic"},
        "model": "claude-sonnet-4-5",
        "fingerprint": {"tools": "a".repeat(64), "instructions": "b".repeat(64), "messages": []}
    });
    assert_eq!(
        status(&internal, &RECORD_MODEL_CALL, &[], Some(call)).await,
        400
    );
    let malformed = Some(answer_choosing(PROJECT, "Add Note"));
    assert_eq!(
        status(&internal, &RECORD_OUTCOME, &["1"], malformed).await,
        400
    );
    let elsewhere = Some(answer_choosing("nope", "add_note"));
    assert_eq!(
        status(&internal, &RECORD_OUTCOME, &["1"], elsewhere).await,
        404
    );
}

/// A Grant of the notes connector's one endpoint to `tool`, which reads or writes.
async fn grant(database: &Database, tool: &str, effect: &str) {
    sqlx::query(
        "INSERT INTO tool_grant (project_id, tool, connector, endpoint, method, path, effect)
         VALUES ($1::uuid, $2, 'notes', 'create', 'POST', '/notes', $3)",
    )
    .bind(PROJECT)
    .bind(tool)
    .bind(effect)
    .execute(&database.admin)
    .await
    .unwrap();
}

#[tokio::test]
async fn platform_answers_are_declared_in_postgres() {
    let database = database().await;
    grant(&database, "add_note", "write").await;
    grant(&database, "count_notes", "read").await;
    let (platform, _) = serve(platform::without_vault(&database.app)).await;
    let input = json!({"text": "hello"});
    let write = Some(tool_call("add_note", &input));
    let accepted: Value = platform
        .call(&REQUEST_TOOL_CALL, &[PROJECT], write.as_ref())
        .await
        .unwrap()
        .json()
        .unwrap();
    assert_eq!(accepted["state"], "waiting");
    let read = platform
        .call(
            &REQUEST_TOOL_CALL,
            &[PROJECT],
            Some(&tool_call("count_notes", &input)),
        )
        .await
        .unwrap();
    assert_eq!(
        (read.status, read.json::<Value>().unwrap()["state"].clone()),
        (202, json!("queued"))
    );
    let ungranted = Some(tool_call("drop_notes", &input));
    assert_eq!(
        status(&platform, &REQUEST_TOOL_CALL, &[PROJECT], ungranted).await,
        404
    );
    let (id, approval) = (
        accepted["id"].as_str().unwrap(),
        accepted["approval_id"].as_str().unwrap(),
    );
    assert_eq!(
        status(&platform, &READ_TOOL_CALL, &[PROJECT, id], None).await,
        200
    );
    assert_eq!(
        status(&platform, &READ_TOOL_CALL, &[PROJECT, NOTHING], None).await,
        404
    );
    assert_eq!(
        status(&platform, &APPROVE, &[PROJECT, approval], None).await,
        200
    );
    assert_eq!(
        status(&platform, &APPROVE, &[PROJECT, approval], None).await,
        409
    );
}

#[tokio::test]
async fn internal_answers_are_declared_in_postgres() {
    let database = database().await;
    let (_, internal) = serve(platform::without_vault(&database.app)).await;
    let queued = run(&database, PROJECT, "queued").await;
    assert_eq!(
        status(&internal, &HAND_OUT_WORK, &[PROJECT], None).await,
        200
    );
    assert_eq!(
        status(&internal, &HAND_OUT_WORK, &[PROJECT], None).await,
        204
    );
    let finished = [PROJECT, queued.as_str()];
    assert_eq!(
        status(&internal, &FINISH_RUN, &finished, Some(result("succeeded"))).await,
        204
    );
    assert_eq!(
        status(&internal, &FINISH_RUN, &finished, Some(result("failed"))).await,
        409
    );
    let running = run(&database, PROJECT, "running").await;
    let call = Some(notes_call(running.as_str()));
    assert_eq!(
        status(&internal, &RECORD_CALL, &[], call.clone()).await,
        409
    );
    let asked = Some(asked_call(1, "notes.create"));
    let ran = [PROJECT, running.as_str()];
    let decision = |asked: Option<Value>| {
        let internal = &internal;
        async move {
            let answer = internal
                .call(&ASK_CALL, &ran, asked.as_ref())
                .await
                .unwrap();
            assert_eq!(answer.status, 200);
            answer.json::<Value>().unwrap()["decision"].clone()
        }
    };
    assert_eq!(decision(asked.clone()).await, "refused");
    allowed(&database, PROJECT).await;
    assert_eq!(decision(asked).await, "send");
    assert_eq!(status(&internal, &RECORD_CALL, &[], call).await, 201);
}
