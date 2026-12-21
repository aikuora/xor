use super::*;

const RUN: &str = "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22";

fn request() -> Request {
    Request {
        project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
        run_id: RUN.to_owned(),
        sequence: 2,
        connector: "notes".to_owned(),
        endpoint: "create".to_owned(),
        method: "POST".to_owned(),
        path: "/notes".to_owned(),
    }
}

fn asked(sequence: u32, endpoint: &str) -> Asked {
    Asked {
        sequence,
        endpoint: endpoint.to_owned(),
        body: String::new(),
    }
}

#[test]
fn a_request_is_taken_only_for_the_call_it_was_issued_for() {
    let request = request();
    assert!(issued_for(&request, RUN, &asked(2, "notes.create")));
    assert!(!issued_for(&request, RUN, &asked(1, "notes.create")));
    assert!(!issued_for(
        &request,
        "7a1c3e5f-0000-4000-8000-000000000002",
        &asked(2, "notes.create")
    ));
    for other in [
        "notes.list",
        "slack.create",
        "notes",
        "notescreate",
        "notes.create.x",
        "",
    ] {
        assert!(!issued_for(&request, RUN, &asked(2, other)), "{other}");
    }
}

#[test]
fn sends_the_body_as_json_text() {
    assert_eq!(
        body_of(r#"{"body": {"text": "hello"}}"#).unwrap(),
        r#"{"text":"hello"}"#
    );
    assert_eq!(body_of(r#"{"path": {}, "query": {}}"#).unwrap(), "");
    assert_eq!(body_of("{}").unwrap(), "");
}

#[test]
fn refuses_facts_it_cannot_send_and_anything_else() {
    for request in [
        r#"{"query": {"folder": "work"}}"#,
        r#"{"path": {"id": 1}}"#,
        r#"{"query": "folder=work"}"#,
        r#"{"headers": {}}"#,
        r#"["body"]"#,
        "not json",
    ] {
        assert!(body_of(request).is_err(), "{request}");
    }
}

#[test]
fn an_output_over_the_limit_fails_the_run() {
    let run = |result| {
        Finished::from(ToolRun {
            result,
            startup_micros: 7,
        })
    };
    assert!(run(Ok("x".repeat(OUTPUT_MAX_CHARS))).succeeded);
    let over = run(Ok("x".repeat(OUTPUT_MAX_CHARS + 1)));
    assert!(!over.succeeded);
    assert_eq!(over.output, "the tool's output is too large");
    let failed = run(Err("no".to_owned()));
    assert_eq!(
        (
            failed.succeeded,
            failed.output.as_str(),
            failed.startup_micros
        ),
        (false, "no", 7)
    );
}

#[test]
fn the_work_contract_declares_the_output_limit_sandbox_enforces() {
    let schema =
        serde_json::to_value(<protocol::RunResult as utoipa::PartialSchema>::schema()).unwrap();
    let declared = schema["properties"]["output"]["maxLength"].as_u64();
    assert_eq!(declared, u64::try_from(OUTPUT_MAX_CHARS).ok());
}
