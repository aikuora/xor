use super::*;

fn request() -> Request {
    Request {
        project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
        run_id: "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22".to_owned(),
        connector: "notes".to_owned(),
        method: "POST".to_owned(),
        path: "/notes".to_owned(),
    }
}

#[test]
fn allows_only_its_own_method_and_path() {
    let request = request();
    assert!(allows(&request, "POST", "/notes"));
    assert!(!allows(&request, "GET", "/notes"));
    assert!(!allows(&request, "POST", "/notes/1"));
    assert!(!allows(&request, "post", "/notes"));
}

#[test]
fn a_tool_name_never_leaves_the_folder() {
    assert!(is_tool_name("add_note"));
    for name in ["", "../add_note", "add-note", "Add", "a/b", "a.wasm"] {
        assert!(!is_tool_name(name), "{name}");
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
