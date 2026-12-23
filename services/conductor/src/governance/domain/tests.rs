use super::approvals::APPROVAL_MAX_SECONDS;
use super::*;

use crate::ids::RunId;
use serde_json::json;

use crate::trees::{Action, InterfaceTree};

fn pending() -> Approval {
    Approval {
        run: RunId::parse("6c1d2e3f-4a5b-4c6d-8e7f-9a0b1c2d3e4f").unwrap(),
        step: None,
        person: None,
        state: ApprovalState::Pending,
        past: false,
        answered: None,
    }
}

/// A tree of `version` whose effect holds a text and both answers, as conductor keeps it.
fn tree(version: u32) -> InterfaceTree {
    serde_json::from_value(json!({
        "id": "5f0c7a3e-2b1d-4e8f-9a6c-3d2e1f0a9b8c",
        "version": version,
        "root": {
            "kind": "effect", "id": "effect", "tool": "add_note", "connector": "notes",
            "host": "api.notes.example", "method": "POST", "path": "/notes", "write": true,
            "children": [
                {"kind": "text", "id": "description", "text": "Adds a note."},
                {"kind": "action", "id": "approve", "action": "approve"},
                {"kind": "action", "id": "reject", "action": "reject"}
            ]
        }
    }))
    .unwrap()
}

#[test]
fn a_pending_approval_takes_an_action_of_its_trees_version() {
    let shown = tree(1);
    let approval = pending();
    assert_eq!(
        judge_answer(&approval, Some(&shown), (1, "approve")),
        Ok(Action::Approve)
    );
    assert_eq!(
        judge_answer(&approval, Some(&shown), (1, "reject")),
        Ok(Action::Reject)
    );
}

/// Approvals attack 5, in part: an approval answered, expired or cancelled takes no answer.
#[test]
fn an_approval_is_answered_once_and_only_while_it_waits() {
    let shown = tree(1);
    for (state, conflict) in [
        (ApprovalState::Approved, Conflict::Answered),
        (ApprovalState::Rejected, Conflict::Answered),
        (ApprovalState::Expired, Conflict::Expired),
        (ApprovalState::Cancelled, Conflict::Cancelled),
    ] {
        let approval = Approval { state, ..pending() };
        assert_eq!(
            judge_answer(&approval, Some(&shown), (1, "approve")),
            Err(conflict),
            "{state:?}"
        );
    }
    let past = Approval {
        past: true,
        ..pending()
    };
    assert!(past.expires());
    assert_eq!(
        judge_answer(&past, Some(&shown), (1, "approve")),
        Err(Conflict::Expired)
    );
}

/// Approvals attack 6, in part: only the version shown answers, and only with one of its actions.
#[test]
fn an_answer_names_the_trees_version_and_one_of_its_actions() {
    let approval = pending();
    let shown = tree(2);
    for version in [1, 3, 0] {
        assert_eq!(
            judge_answer(&approval, Some(&shown), (version, "approve")),
            Err(Conflict::Version),
            "{version}"
        );
    }
    assert_eq!(
        judge_answer(&approval, None, (1, "approve")),
        Err(Conflict::Version)
    );
    for node in ["effect", "description", "Approve", "approve/", ""] {
        assert_eq!(
            judge_answer(&approval, Some(&shown), (2, node)),
            Err(Conflict::Node),
            "{node:?}"
        );
    }
}

#[test]
fn an_approval_waits_a_positive_lifetime_of_at_most_a_week() {
    assert_eq!(ApprovalLifetime::default().seconds(), 86_400);
    assert_eq!(
        ApprovalLifetime::new(APPROVAL_MAX_SECONDS).map(ApprovalLifetime::seconds),
        Some(604_800)
    );
    assert_eq!(ApprovalLifetime::new(0), None);
    assert_eq!(ApprovalLifetime::new(APPROVAL_MAX_SECONDS + 1), None);
    for state in ApprovalState::ALL {
        assert_eq!(ApprovalState::parse(state.as_str()), Some(state));
    }
}

#[test]
fn tool_names_are_plain() {
    assert!(ToolName::parse("add_note").is_some());
    for text in ["", "Add", "add-note", "a/b", &"a".repeat(TOOL_NAME_MAX + 1)] {
        assert!(ToolName::parse(text).is_none(), "{text}");
    }
}

#[test]
fn only_known_methods_and_effects_parse() {
    assert_eq!(Method::parse("POST"), Some(Method::Post));
    assert_eq!(Method::parse("post"), None);
    assert_eq!(Effect::parse("write"), Some(Effect::Write));
    assert_eq!(Effect::parse("delete"), None);
}
