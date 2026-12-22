use super::*;

const RUN: &str = "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22";

fn request() -> Request {
    Request {
        project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
        run_id: RUN.to_owned(),
        step_id: "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b".to_owned(),
        sequence: 2,
        connector: "notes".to_owned(),
        endpoint: "create".to_owned(),
        method: "POST".to_owned(),
        path: "/notes".to_owned(),
        declaration: None,
        facts: String::new(),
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
        let run = ToolRun {
            ended: Ended::Returned(result),
            startup_micros: 7,
        };
        Finished::of(run, 9)
    };
    assert_eq!(
        run(Ok("x".repeat(OUTPUT_MAX_CHARS))).outcome,
        Outcome::Succeeded
    );
    let over = run(Ok("x".repeat(OUTPUT_MAX_CHARS + 1)));
    assert_eq!(over.outcome, Outcome::Failed);
    assert_eq!(over.output, "the tool's output is too large");
    let failed = run(Err("no".to_owned()));
    assert_eq!(
        (
            failed.outcome,
            failed.output.as_str(),
            failed.startup_micros,
            failed.run_micros
        ),
        (Outcome::Failed, "no", 7, 9)
    );
}

/// An attempt a call stopped ends as that call says: waiting for its approval, diverged, or
/// failed for a call whose answer is not known; only `diverged` and `uncertain` refusals stop it.
#[test]
fn an_attempt_stopped_at_a_call_ends_as_the_call_says() {
    let stopped = |stop| {
        let run = ToolRun {
            ended: Ended::Stopped(stop),
            startup_micros: 7,
        };
        let finished = Finished::of(run, 9);
        (finished.outcome, finished.output)
    };
    assert_eq!(stopped(Stop::Waiting), (Outcome::Waiting, String::new()));
    assert_eq!(
        stopped(Stop::Diverged),
        (Outcome::Diverged, DIVERGED.to_owned())
    );
    assert_eq!(
        stopped(Stop::Uncertain),
        (Outcome::Failed, UNCERTAIN.to_owned())
    );
    assert_eq!(Stop::refused("diverged"), Some(Stop::Diverged));
    assert_eq!(Stop::refused("uncertain"), Some(Stop::Uncertain));
    assert_eq!(Stop::refused("no_grant"), None);
    for outcome in [
        Outcome::Succeeded,
        Outcome::Failed,
        Outcome::Waiting,
        Outcome::Diverged,
    ] {
        assert!(
            protocol::OUTCOMES.contains(&outcome.as_str()),
            "{outcome:?}"
        );
    }
}

#[test]
fn the_work_contract_declares_the_output_limit_sandbox_enforces() {
    let schema =
        serde_json::to_value(<protocol::RunResult as utoipa::PartialSchema>::schema()).unwrap();
    let declared = schema["properties"]["output"]["maxLength"].as_u64();
    assert_eq!(declared, u64::try_from(OUTPUT_MAX_CHARS).ok());
}

#[test]
fn a_run_names_its_versions_component_by_a_version_id_and_a_sha256_or_runs_the_placed_one() {
    let version = "7D1E0C52-3F9A-4B6E-9A0D-1C2B3D4E5F60";
    let sha256 = "9f2c1d0e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f10";
    let named = |version: Option<&str>, sha256: Option<&str>| {
        Tools::named(version.map(str::to_owned), sha256.map(str::to_owned))
    };
    assert_eq!(named(None, None), Tools::Placed);
    assert_eq!(
        named(Some(version), Some(sha256)),
        Tools::Kept {
            version: version.to_ascii_lowercase(),
            sha256: sha256.to_owned()
        }
    );
    for (version, sha256) in [
        (Some(version), None),
        (None, Some(sha256)),
        (Some("../../builds/next"), Some(sha256)),
        (Some(version), Some("../9f2c1d0e")),
        (Some(version), Some(&sha256.to_uppercase())),
    ] {
        assert_eq!(
            named(version, sha256),
            Tools::Missing,
            "{version:?} {sha256:?}"
        );
    }
}
