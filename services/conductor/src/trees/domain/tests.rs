use super::*;

fn declared() -> BTreeMap<String, Travel> {
    BTreeMap::from([
        ("amount".to_owned(), Travel::Body),
        ("text".to_owned(), Travel::Body),
    ])
}

fn shown(canonical: &str, description: &str) -> Shown {
    Shown {
        tool: "add_note".to_owned(),
        connector: "notes".to_owned(),
        host: "api.notes.example".to_owned(),
        method: "POST".to_owned(),
        path: "/notes".to_owned(),
        write: true,
        facts: shown_facts(canonical, &declared()).unwrap(),
        description: description.to_owned(),
    }
}

#[test]
fn an_approvals_tree_is_its_effect_with_its_text_its_facts_and_both_answers() {
    let root = effect_tree(shown(r#"{"text":"hello"}"#, "Adds a note."));
    let tree = InterfaceTree {
        id: "5f0c7a3e-2b1d-4e8f-9a6c-3d2e1f0a9b8c".to_owned(),
        version: FIRST_VERSION,
        root,
    };
    assert_eq!(serde_json::to_value(&tree).unwrap(), example_tree());
    let read: InterfaceTree = serde_json::from_value(example_tree()).unwrap();
    assert_eq!(read, tree);
}

#[test]
fn a_tool_without_a_description_shows_no_text() {
    let Node::Effect { children, .. } = effect_tree(shown("", "")) else {
        panic!("the root is the effect");
    };
    assert_eq!(
        children,
        [
            Node::Action {
                id: "approve".to_owned(),
                action: Action::Approve
            },
            Node::Action {
                id: "reject".to_owned(),
                action: Action::Reject
            },
        ]
    );
}

/// Approvals attack 7, in part: each fact the tree shows is the value that leaves, written back as
/// the very canonical text the record route checks and `egress` sends, numbers included.
#[test]
fn the_facts_a_tree_shows_are_the_text_that_leaves() {
    let canonical = r#"{"amount":1e+300,"tags":["a",{"b":1.5}],"text":"hello \u0007"}"#;
    let facts = shown_facts(canonical, &declared()).unwrap();
    assert_eq!(
        facts
            .iter()
            .map(|(name, ..)| name.as_str())
            .collect::<Vec<_>>(),
        ["amount", "tags", "text"]
    );
    assert_eq!(facts[0].1, Travel::Body);
    let written: Map<String, Value> = facts
        .into_iter()
        .map(|(name, _, value)| (name, value))
        .collect();
    assert_eq!(serde_json::to_string(&written).unwrap(), canonical);
}

/// Approvals attack 8, in part: a builder's text that holds markup is a text node, kept as written
/// and carried as a JSON string; no node kind carries markup to draw.
#[test]
fn a_builders_text_with_markup_stays_a_text() {
    let markup = "<img src=x onerror=alert(1)> Adds a <b>note</b>.";
    let Node::Effect { children, .. } = effect_tree(shown("", markup)) else {
        panic!("the root is the effect");
    };
    assert_eq!(
        children[0],
        Node::Text {
            id: "description".to_owned(),
            text: markup.to_owned()
        }
    );
    let written = serde_json::to_value(&children[0]).unwrap();
    assert_eq!(written["text"], markup);
    assert_eq!(
        written.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["id", "kind", "text"]
    );
}

#[test]
fn only_an_action_node_answers() {
    let root = effect_tree(shown(r#"{"text":"hello"}"#, "Adds a note."));
    assert_eq!(root.action("approve"), Some(Action::Approve));
    assert_eq!(root.action("reject"), Some(Action::Reject));
    for id in [
        "effect",
        "description",
        "fact-text",
        "approve ",
        "Approve",
        "",
    ] {
        assert_eq!(root.action(id), None, "{id:?}");
    }
}

#[test]
fn a_field_no_node_has_never_leaves_and_a_kind_no_tree_has_is_refused() {
    let mut surprise = example_tree();
    surprise["root"]["children"][0]["html"] = "<b>note</b>".into();
    let read: InterfaceTree = serde_json::from_value(surprise).unwrap();
    assert_eq!(serde_json::to_value(&read).unwrap(), example_tree());
    let mut unknown = example_tree();
    unknown["root"]["children"][0]["kind"] = "markup".into();
    assert!(serde_json::from_value::<InterfaceTree>(unknown).is_err());
}

/// A step with no facts shows none, and facts that are no JSON object are an error rather than
/// shown as none, so a tree never shows fewer facts than leave.
#[test]
fn a_step_with_no_facts_shows_none_and_facts_that_are_no_object_are_an_error() {
    assert_eq!(shown_facts("", &declared()).unwrap(), Vec::new());
    for kept in [r#"{"text":"hel"#, "[1]", "null"] {
        assert!(shown_facts(kept, &declared()).is_err(), "{kept}");
    }
}
