//! conductor's documents are the committed contracts, and every answer its served routes give is
//! one they declare. Answers that need the store run against conductor's own migrations in
//! PostgreSQL 18, in tests whose names end in `in_postgres`; the others reach no store.

use std::sync::OnceLock;

use link::Answer;
use protocol::{CallClaims, RequestPurpose};
use schema::{Operation, Served, committed};
use serde_json::{Value, json};

use crate::callers::testing::keyed;
use crate::database::testing::{Database, PROJECT, allowed, database, run};
use crate::identity::tests::exchange::END_USER;
use crate::identity::tests::platformed;
use crate::ids::RunId;
use crate::platform::{self, Platform};
use crate::requests::Requests;
use crate::requests::testing::{model_request, signed};
use crate::{internal_api, platform_api};

use super::{deploy, events, governance, operation, platform, record, work};

const PLATFORM: &str = "external/platform.openapi.json";
const GOVERNANCE: &str = "external/governance.openapi.json";
const WORK: &str = "internal/work.openapi.json";
const RECORD: &str = "internal/record.openapi.json";
const OPERATION: &str = "external/operation.openapi.json";
const DEPLOY: &str = "external/deploy.openapi.json";
const EVENTS: &str = "external/events.openapi.json";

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
const READ_APPROVAL: Operation = Operation {
    contract: PLATFORM,
    method: "GET",
    path: "/v1/projects/{project_id}/approvals/{approval_id}",
};
const ANSWER_APPROVAL: Operation = Operation {
    contract: PLATFORM,
    method: "POST",
    path: "/v1/projects/{project_id}/approvals/{approval_id}/answer",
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
        (GOVERNANCE, governance()),
        (OPERATION, operation()),
        (EVENTS, events()),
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
    let internal = Served::start(keyed(internal_api(platform))).await.unwrap();
    (public, internal)
}

/// The request keys every platform here signs and checks with, so a test plays `egress` with
/// the requests conductor signed.
fn requests() -> &'static Requests {
    static REQUESTS: OnceLock<Requests> = OnceLock::new();
    REQUESTS.get_or_init(crate::requests::testing::requests)
}

/// conductor's stores in `pool`, with a `vault` and an `egress` nothing reaches.
fn platform_of(pool: &sqlx::PgPool) -> Platform {
    platform::testing::with_requests(pool, (None, None), requests().clone())
}

/// Stores that are never reached: every answer below comes before a query.
async fn without_store() -> (Served, Served) {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://nobody@127.0.0.1:1/none")
        .unwrap();
    serve(platform_of(&pool)).await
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

/// The call of `run` to the notes connector's one endpoint, as its step `step`, with the request
/// conductor signed for it.
fn notes_call(run: &str, step: &str) -> Value {
    let call = CallClaims {
        run_id: run.to_owned(),
        step_id: step.to_owned(),
        sequence: 1,
        connector: "notes".to_owned(),
        endpoint: "create".to_owned(),
        method: "POST".to_owned(),
        path: "/notes".to_owned(),
    };
    let request = signed(requests(), PROJECT, RequestPurpose::Connector(call));
    json!({"request": request, "body": "{\"text\":\"hello\"}"})
}

fn answer(version: u64, node: &str) -> Value {
    json!({"tree_version": version, "node": node})
}

fn result(outcome: &str) -> Value {
    json!({"outcome": outcome, "output": "{\"id\":1}", "startup_micros": 1830,
        "run_micros": 2400})
}

#[tokio::test]
async fn end_user_refusals_without_a_platform_token_are_declared() {
    let (platform, _) = without_store().await;
    let hello = tool_call("add_note", &json!({"text": "hello"}));
    let approve = answer(1, "approve");
    for (operation, values, body) in [
        (&REQUEST_TOOL_CALL, vec!["nope"], Some(&hello)),
        (&REQUEST_TOOL_CALL, vec![PROJECT], Some(&hello)),
        (&READ_TOOL_CALL, vec![PROJECT, "nope"], None),
        (&READ_APPROVAL, vec![PROJECT, "nope"], None),
        (&ANSWER_APPROVAL, vec![PROJECT, "nope"], Some(&approve)),
    ] {
        for bearer in [None, Some("not-a-platform-token")] {
            let answer = platform
                .call_as(operation, &values, bearer, body)
                .await
                .unwrap();
            assert_eq!(answer.status, 401, "{}", operation.path);
        }
    }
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
    let malformed = Some(notes_call("nope", NOTHING));
    assert_eq!(status(&internal, &RECORD_CALL, &[], malformed).await, 409);
    let mut unsigned = notes_call(NOTHING, NOTHING);
    unsigned["request"] = json!(protocol::SIGNED_REQUEST_EXAMPLE);
    assert_eq!(
        status(&internal, &RECORD_CALL, &[], Some(unsigned)).await,
        403
    );
    let asked = Some(asked_call(1, "notes.create"));
    assert_eq!(
        status(&internal, &ASK_CALL, &[PROJECT, "nope"], asked).await,
        404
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
    let mut call = json!({
        "project_id": PROJECT, "session_id": NOTHING, "session_step": "t1/a1",
        "agent": "assistant", "provider": {"name": "anthropic", "kind": "anthropic"},
        "model": "claude-sonnet-4-5",
        "fingerprint": {"tools": "a".repeat(64), "instructions": "b".repeat(64), "messages": []}
    });
    call["request"] = json!(model_request(requests(), &call));
    assert_eq!(
        status(&internal, &RECORD_MODEL_CALL, &[], Some(call.clone())).await,
        400
    );
    let mut elsewhere = call;
    elsewhere["model"] = json!("claude-opus-4-1");
    assert_eq!(
        status(&internal, &RECORD_MODEL_CALL, &[], Some(elsewhere)).await,
        403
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

/// A Grant of the notes connector's one endpoint to `tool` in `project`, which reads or writes.
async fn grant(database: &Database, project: &str, (tool, effect): (&str, &str)) {
    sqlx::query(
        "INSERT INTO tool_grant (project_id, tool, connector, endpoint, method, path, effect)
         VALUES ($1::uuid, $2, 'notes', 'create', 'POST', '/notes', $3)",
    )
    .bind(project)
    .bind(tool)
    .bind(effect)
    .execute(&database.admin)
    .await
    .unwrap();
}

/// A live credential of the notes connector in `project`, so its calls may leave.
async fn notes_credential(database: &Database, project: &str) {
    sqlx::query(
        "INSERT INTO connector_credential (project_id, connector) VALUES ($1::uuid, 'notes')",
    )
    .bind(project)
    .execute(&database.admin)
    .await
    .unwrap();
}

/// The platform API served for a project of the identity harness, whose end user calls it with
/// the platform token their app traded for.
struct EndUserApi {
    api: Served,
    token: String,
}

impl EndUserApi {
    async fn call(
        &self,
        operation: &Operation<'_>,
        values: &[&str],
        body: Option<Value>,
    ) -> Answer {
        self.api
            .call_as(operation, values, Some(&self.token), body.as_ref())
            .await
            .unwrap()
    }

    async fn status(&self, operation: &Operation<'_>, values: &[&str], body: Option<Value>) -> u16 {
        self.call(operation, values, body).await.status
    }
}

#[tokio::test]
async fn platform_answers_are_declared_in_postgres() {
    let platformed = platformed().await;
    let project = platformed.project.as_str();
    grant(&platformed.database, project, ("add_note", "write")).await;
    grant(&platformed.database, project, ("count_notes", "read")).await;
    notes_credential(&platformed.database, project).await;
    let platform = EndUserApi {
        api: serve(platformed.platform.clone()).await.0,
        token: platformed.end_user(END_USER).await,
    };
    let input = json!({"text": "hello"});
    let not_an_object = Some(tool_call("add_note", &json!("hello")));
    assert_eq!(
        platform
            .status(&REQUEST_TOOL_CALL, &[project], not_an_object)
            .await,
        400
    );
    let write = Some(tool_call("add_note", &input));
    let accepted = platform.call(&REQUEST_TOOL_CALL, &[project], write).await;
    let accepted: Value = accepted.json().unwrap();
    assert_eq!(accepted, json!({"id": accepted["id"], "state": "queued"}));
    let count = Some(tool_call("count_notes", &input));
    let read = platform.call(&REQUEST_TOOL_CALL, &[project], count).await;
    assert_eq!(
        (read.status, read.json::<Value>().unwrap()["state"].clone()),
        (202, json!("queued"))
    );
    let ungranted = Some(tool_call("drop_notes", &input));
    assert_eq!(
        platform
            .status(&REQUEST_TOOL_CALL, &[project], ungranted)
            .await,
        404
    );
    let id = accepted["id"].as_str().unwrap();
    let approval = platformed.until_it_waits(id).await;
    let approval = approval.as_str();
    assert_eq!(
        platform.status(&READ_TOOL_CALL, &[project, id], None).await,
        200
    );
    assert_eq!(
        platform
            .status(&READ_TOOL_CALL, &[project, NOTHING], None)
            .await,
        404
    );
    approval_answers_are_declared(&platform, [project, approval]).await;
}

/// Each status the approval routes declare but 401, for `waits`, a project and an approval of the
/// token's person that waits.
async fn approval_answers_are_declared(platform: &EndUserApi, waits: [&str; 2]) {
    assert_eq!(platform.status(&READ_APPROVAL, &waits, None).await, 200);
    let nothing = [waits[0], NOTHING];
    assert_eq!(platform.status(&READ_APPROVAL, &nothing, None).await, 404);
    let approve = || Some(answer(1, "approve"));
    assert_eq!(
        platform.status(&ANSWER_APPROVAL, &nothing, approve()).await,
        404
    );
    let unversioned = Some(json!({"node": "approve"}));
    assert_eq!(
        platform.status(&ANSWER_APPROVAL, &waits, unversioned).await,
        400
    );
    assert_eq!(
        platform.status(&ANSWER_APPROVAL, &waits, approve()).await,
        200
    );
    assert_eq!(
        platform.status(&ANSWER_APPROVAL, &waits, approve()).await,
        409
    );
}

#[tokio::test]
async fn internal_answers_are_declared_in_postgres() {
    let database = database().await;
    let (_, internal) = serve(platform_of(&database.app)).await;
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
    let writing = run(&database, PROJECT, "running").await;
    // A call over its limits is recorded with the person its run acts for, so it reaches the store.
    let long = Some(asked_call(1, &"n".repeat(130)));
    assert_eq!(
        status(&internal, &ASK_CALL, &[PROJECT, writing.as_str()], long).await,
        400
    );
    let call = Some(notes_call(writing.as_str(), NOTHING));
    assert_eq!(
        status(&internal, &RECORD_CALL, &[], call.clone()).await,
        409
    );
    assert_eq!(decision(&internal, &writing).await["decision"], "refused");
    allowed(&database, PROJECT).await;
    assert_eq!(
        decision(&internal, &writing).await,
        json!({"decision": "wait"})
    );
    let waits = [PROJECT, writing.as_str()];
    assert_eq!(
        status(&internal, &FINISH_RUN, &waits, Some(result("waiting"))).await,
        204
    );
    read_answered_and_replayed(&database, &internal).await;
}

/// The call route's decision on a running run's first call, `notes.create` with its facts.
async fn decision(internal: &Served, run: &RunId) -> Value {
    let values = [PROJECT, run.as_str()];
    let asked = asked_call(1, "notes.create");
    let answer = internal.call(&ASK_CALL, &values, Some(&asked)).await;
    let answer = answer.unwrap();
    assert_eq!(answer.status, 200);
    answer.json::<Value>().unwrap()
}

/// A read is sent, recorded and answered once, and its replay gets its answer back.
async fn read_answered_and_replayed(database: &Database, internal: &Served) {
    let reading = run(database, PROJECT, "running").await;
    grant(database, PROJECT, ("count_notes", "read")).await;
    sqlx::query("UPDATE run SET tool = 'count_notes' WHERE id = $1::uuid")
        .bind(reading.as_str())
        .execute(&database.admin)
        .await
        .unwrap();
    let sent = decision(internal, &reading).await;
    assert_eq!(sent["decision"], "send");
    let recorded = json!({"request": sent["request"], "body": "{\"text\":\"hello\"}"});
    let recorded = internal.call(&RECORD_CALL, &[], Some(&recorded)).await;
    let entry = recorded.unwrap().json::<Value>().unwrap()["entry_id"].to_string();
    let answered = json!({"project_id": PROJECT,
        "connector_call": {"answered": {"status": 200, "body": "[]"}}});
    for expected in [201, 409] {
        let outcome = Some(answered.clone());
        assert_eq!(
            status(internal, &RECORD_OUTCOME, &[&entry], outcome).await,
            expected
        );
    }
    assert_eq!(
        decision(internal, &reading).await,
        json!({"decision": "replay", "answer": {"status": 200, "body": "[]"}})
    );
}
