use super::*;

fn summary(id: &str, agent: &str, state: &str) -> SessionSummary {
    SessionSummary {
        id: id.to_owned(),
        agent: agent.to_owned(),
        state: state.to_owned(),
        created_at: "2026-12-21T10:00:00Z".to_owned(),
    }
}

fn model_step() -> TraceStep {
    TraceStep {
        session_step: "t1/a1/1".to_owned(),
        kind: "model".to_owned(),
        state: "answered".to_owned(),
        start: "2026-12-21T10:00:01Z".to_owned(),
        duration_ms: Some(1830),
        provider: Some(TraceProvider {
            name: "anthropic".to_owned(),
            kind: "anthropic".to_owned(),
        }),
        model: Some("claude-opus-5-5".to_owned()),
        tokens: Some(
            [
                ("reasoning", 20),
                ("output", 64),
                ("input", 812),
                ("cache_read", 700),
            ]
            .map(|(kind, count)| (kind.to_owned(), count))
            .into(),
        ),
        finish: Some("tool_calls".to_owned()),
        tool: None,
        run_state: None,
        error_code: None,
    }
}

fn tool_step() -> TraceStep {
    TraceStep {
        session_step: "t1/a1/c1".to_owned(),
        kind: "tool".to_owned(),
        state: "waiting".to_owned(),
        start: "2026-12-21T10:00:03Z".to_owned(),
        duration_ms: None,
        provider: None,
        model: None,
        tokens: None,
        finish: None,
        tool: Some("add_note".to_owned()),
        run_state: Some("waiting".to_owned()),
        error_code: None,
    }
}

#[test]
fn a_session_id_is_a_uuid() {
    let id = SessionId::parse("2C9D4E1F-7A3B-4C5D-8E6F-1A2B3C4D5E6F").unwrap();
    assert_eq!(id.as_str(), "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f");
    for text in [
        "",
        "2c9d4e1f",
        "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6",
        "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6fa",
        "2c9d4e1f+7a3b-4c5d-8e6f-1a2b3c4d5e6f",
        "../4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
        "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5é",
    ] {
        assert_eq!(SessionId::parse(text), Err(NotASession(text.to_owned())));
    }
}

#[test]
fn sessions_are_listed_newest_first_in_aligned_columns() {
    let sessions = [
        summary(
            "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
            "assistant",
            "waiting",
        ),
        summary("7b1e3c5a-2d4f-4e6a-9b8c-0d1e2f3a4b5c", "helper", "idle"),
    ];
    assert_eq!(
        listed("p", &sessions),
        "SESSION                               AGENT      STATE    OPENED\n\
         2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f  assistant  waiting  2026-12-21T10:00:00Z\n\
         7b1e3c5a-2d4f-4e6a-9b8c-0d1e2f3a4b5c  helper     idle     2026-12-21T10:00:00Z\n"
    );
}

#[test]
fn a_project_without_sessions_says_so() {
    assert_eq!(listed("p", &[]), "Project p has no session yet.\n");
}

#[test]
fn a_trace_shows_each_step_with_its_tokens_in_their_order_and_no_content() {
    let trace = SessionTrace {
        session: summary(
            "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
            "assistant",
            "waiting",
        ),
        turns: vec![TurnTrace {
            turn: 1,
            steps: vec![model_step(), tool_step()],
        }],
    };
    assert_eq!(
        traced(&trace),
        "Session 2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f with the agent assistant, waiting, opened 2026-12-21T10:00:00Z.\n\
         Turn 1:\n  \
         t1/a1/1 model answered, started 2026-12-21T10:00:01Z, 1830 ms; provider anthropic (anthropic); model claude-opus-5-5; tokens input 812, output 64, cache_read 700, reasoning 20; finish tool_calls\n  \
         t1/a1/c1 tool waiting, started 2026-12-21T10:00:03Z, not ended; tool add_note; run waiting\n"
    );
}

#[test]
fn a_failed_step_names_its_error_and_its_empty_tokens() {
    let mut failed = model_step();
    failed.state = "failed".to_owned();
    failed.tokens = Some(BTreeMap::from([("audio".to_owned(), 3)]));
    failed.finish = None;
    failed.error_code = Some("rate_limited".to_owned());
    let mut uncertain = model_step();
    uncertain.tokens = Some(BTreeMap::new());
    let trace = SessionTrace {
        session: summary("2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f", "assistant", "idle"),
        turns: vec![
            TurnTrace {
                turn: 1,
                steps: vec![failed, uncertain],
            },
            TurnTrace {
                turn: 2,
                steps: Vec::new(),
            },
        ],
    };
    let text = traced(&trace);
    assert!(
        text.contains("; tokens audio 3; error rate_limited\n"),
        "{text}"
    );
    assert!(text.contains("; no tokens; finish tool_calls\n"), "{text}");
    assert!(text.ends_with("Turn 2:\n  no step yet\n"), "{text}");
}

#[test]
fn a_session_without_turns_says_so() {
    let trace = SessionTrace {
        session: summary("2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f", "assistant", "idle"),
        turns: Vec::new(),
    };
    assert!(traced(&trace).ends_with(".\nNo turn yet.\n"));
}
