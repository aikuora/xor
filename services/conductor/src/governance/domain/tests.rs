use super::*;

fn grant(effect: Effect) -> Grant {
    Grant {
        endpoint: Endpoint {
            connector: "notes".to_owned(),
            name: "create".to_owned(),
            method: Method::Post,
            path: "/notes".to_owned(),
        },
        effect,
    }
}

#[test]
fn a_write_waits_for_approval_and_a_read_does_not() {
    assert!(grant(Effect::Write).needs_approval());
    assert!(!grant(Effect::Read).needs_approval());
}

#[test]
fn an_approval_is_answered_once() {
    assert_eq!(
        ApprovalState::Pending.approve(),
        Ok(ApprovalState::Approved)
    );
    assert_eq!(ApprovalState::Approved.approve(), Err(AlreadyAnswered));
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
