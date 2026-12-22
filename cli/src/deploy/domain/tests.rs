use super::*;

fn version(state: State, changes: Vec<Change>, project_admins: u32) -> Version {
    Version {
        number: 1,
        state,
        refusal: None,
        changes,
        project_admins,
        model_providers: Vec::new(),
    }
}

fn provider(name: &str, kind: &str, key: Key) -> ModelProvider {
    ModelProvider {
        name: name.to_owned(),
        kind: kind.to_owned(),
        key,
    }
}

fn first_changes() -> Vec<Change> {
    vec![
        Change::Connector {
            name: "notes".to_owned(),
            host: "api.notes.example".to_owned(),
            credential: "bearer".to_owned(),
        },
        Change::Endpoint {
            connector: "notes".to_owned(),
            name: "create".to_owned(),
            method: "POST".to_owned(),
            path: "/notes".to_owned(),
            effect: "write".to_owned(),
            facts: [("text", "body"), ("folder", "query")]
                .map(|(fact, travel)| (fact.to_owned(), travel.to_owned()))
                .into(),
        },
        Change::Tool {
            name: "add_note".to_owned(),
            uses: vec!["notes.create".to_owned()],
        },
    ]
}

#[test]
fn a_first_version_shows_each_change_and_the_single_admin() {
    assert_eq!(
        answer(&version(State::Active, first_changes(), 1)),
        "Version 1 runs. 3 changes wait for a project admin:\n\
         \x20 + connector notes → api.notes.example (credential: bearer)\n\
         \x20 + endpoint notes.create: POST /notes, write; facts: folder in query, text in body\n\
         \x20 + tool add_note may call notes.create\n\
         This project has 1 project admin: invite another, so approvals never wait on one person.\n"
    );
}

#[test]
fn a_version_that_changes_nothing_approvable_waits_for_no_one() {
    let text = answer(&version(State::Active, Vec::new(), 2));
    assert_eq!(
        text,
        "Version 1 runs. No change waits for a project admin.\n"
    );
    let one = answer(&version(State::Active, first_changes()[..1].to_vec(), 2));
    assert!(one.starts_with("Version 1 runs. 1 change waits for a project admin:\n"));
}

#[test]
fn a_refused_version_says_why_and_does_not_run() {
    let mut refused = version(State::Refused, Vec::new(), 1);
    refused.refusal = Some("the manifest reads process.env".to_owned());
    assert_eq!(
        answer(&refused),
        "Version 1 was refused: the manifest reads process.env\n"
    );
    assert!(!runs(&refused));
    assert!(runs(&version(State::Active, Vec::new(), 1)));
}

#[test]
fn an_endpoint_without_facts_and_an_unknown_change_are_shown() {
    let bare = Change::Endpoint {
        connector: "notes".to_owned(),
        name: "list".to_owned(),
        method: "GET".to_owned(),
        path: "/notes".to_owned(),
        effect: "read".to_owned(),
        facts: BTreeMap::new(),
    };
    let text = answer(&version(State::Active, vec![bare, Change::Unknown], 3));
    assert!(text.contains("  + endpoint notes.list: GET /notes, read; no facts\n"));
    assert!(text.contains("  + a change this version of xor cannot show; update xor\n"));
}

#[test]
fn each_model_provider_that_needs_a_key_is_shown_beside_the_changes() {
    let mut first = version(State::Active, first_changes()[2..].to_vec(), 2);
    first.model_providers = vec![
        provider("anthropic", "anthropic", Key::Needed),
        provider("billing", "anthropic", Key::Entered),
        provider("later", "openai", Key::Unknown),
    ];
    assert_eq!(
        answer(&first),
        "Version 1 runs. 1 change waits for a project admin:\n\
         \x20 + tool add_note may call notes.create\n\
         \x20 + provider anthropic, kind anthropic (needs a key)\n"
    );
    let mut keyed = version(State::Active, Vec::new(), 2);
    keyed.model_providers = vec![provider("billing", "anthropic", Key::Entered)];
    assert_eq!(
        answer(&keyed),
        "Version 1 runs. No change waits for a project admin.\n"
    );
}

/// The deploy API's own examples, as `contracts/external/deploy.openapi.json` holds them.
#[test]
fn the_documents_examples_are_read() {
    let document: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../contracts/external/deploy.openapi.json"
    ))
    .unwrap();
    let examples = document["components"]["schemas"]["Version"]["examples"]
        .as_array()
        .unwrap();
    let read: Vec<Version> = examples
        .iter()
        .map(|example| serde_json::from_value(example.clone()).unwrap())
        .collect();
    assert_eq!(read.len(), examples.len());
    assert!(
        read.iter()
            .any(|each| each.state == State::Refused && each.refusal.is_some())
    );
    assert!(
        read.iter()
            .any(|each| matches!(each.changes.first(), Some(Change::Tool { .. })))
    );
    assert!(read.iter().any(|each| {
        each.model_providers
            .first()
            .is_some_and(|provider| provider.key == Key::Needed)
    }));
}
