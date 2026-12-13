use serde_json::{Value, json};

use super::*;

/// The notes connector with one endpoint, and the tool that uses it.
fn notes() -> Value {
    json!({
        "format": 1,
        "connectors": [{
            "name": "notes",
            "host": "api.notes.example",
            "credential": {"kind": "bearer"},
            "endpoints": {"create": {
                "method": "POST",
                "path": "/notes",
                "effect": "write",
                "facts": {"text": {"in": "body"}, "folder": {"in": "query"}}
            }}
        }],
        "tools": [{"name": "add_note", "description": "Adds a note.", "uses": ["notes.create"]}]
    })
}

fn parsed(value: &Value) -> Result<Manifest, String> {
    parse(&value.to_string())
}

fn refusal(value: &Value) -> String {
    parsed(value).unwrap_err()
}

#[test]
fn a_manifest_of_format_1_is_read() {
    let manifest = parsed(&notes()).unwrap();
    assert_eq!(manifest.connectors[0].endpoints.len(), 1);
    assert_eq!(manifest.tools[0].uses, ["notes.create"]);
}

#[test]
fn an_unknown_format_or_field_is_refused_naming_it() {
    let mut format = notes();
    format["format"] = json!(7);
    assert!(
        refusal(&format).contains("format 7"),
        "{}",
        refusal(&format)
    );
    let mut top = notes();
    top["top_surprise"] = json!(true);
    assert!(refusal(&top).contains("top_surprise"), "{}", refusal(&top));
    let mut nested = notes();
    nested["connectors"][0]["endpoints"]["create"]["endpoint_surprise"] = json!("x");
    assert!(
        refusal(&nested).contains("endpoint_surprise"),
        "{}",
        refusal(&nested)
    );
    let mut missing = notes();
    missing.as_object_mut().unwrap().remove("format");
    assert!(refusal(&missing).contains("no format"));
    assert!(parse("not json").unwrap_err().contains("not JSON"));
}

#[test]
fn names_hosts_paths_and_uses_are_checked() {
    let cases: [(&str, Value); 6] = [
        ("/connectors/0/name", json!("Notes")),
        ("/connectors/0/host", json!("https://api.notes.example")),
        ("/connectors/0/endpoints/create/path", json!("notes")),
        ("/tools/0/name", json!("add note")),
        ("/tools/0/uses", json!(["notes.delete"])),
        ("/tools/0/description", json!("x".repeat(1025))),
    ];
    for (pointer, wrong) in cases {
        let mut manifest = notes();
        *manifest.pointer_mut(pointer).unwrap() = wrong;
        assert!(parsed(&manifest).is_err(), "{pointer}");
    }
    let mut twice = notes();
    let tool = twice["tools"][0].clone();
    twice["tools"].as_array_mut().unwrap().push(tool);
    assert!(refusal(&twice).contains("twice"));
}

#[test]
fn counts_have_limits() {
    let mut many = notes();
    let tool = many["tools"][0].clone();
    many["tools"] = Value::Array(
        (0..=256)
            .map(|index| {
                let mut each = tool.clone();
                each["name"] = json!(format!("tool_{index}"));
                each
            })
            .collect(),
    );
    assert!(refusal(&many).contains("257 tools"), "{}", refusal(&many));
}

fn changed(previous: &Value, next: &Value) -> Vec<Change> {
    changes(Some(&parsed(previous).unwrap()), &parsed(next).unwrap())
}

#[test]
fn a_first_version_makes_everything_it_declares_wait() {
    let found = changes(None, &parsed(&notes()).unwrap());
    assert_eq!(found.len(), 3);
    assert!(matches!(&found[0], Change::Connector { host, .. } if host == "api.notes.example"));
    assert!(matches!(&found[1], Change::Endpoint { facts, .. } if facts.len() == 2));
    assert!(matches!(&found[2], Change::Tool { uses, .. } if uses == &["notes.create"]));
}

#[test]
fn an_unchanged_version_makes_nothing_wait() {
    let mut described = notes();
    described["tools"][0]["description"] = json!("Adds a note to a folder.");
    assert_eq!(changed(&notes(), &notes()), []);
    assert_eq!(changed(&notes(), &described), []);
}

#[test]
fn only_what_changes_waits() {
    let mut host = notes();
    host["connectors"][0]["host"] = json!("api2.notes.example");
    assert!(
        matches!(changed(&notes(), &host).as_slice(), [Change::Connector { host, .. }] if host == "api2.notes.example")
    );
    let mut fact = notes();
    fact["connectors"][0]["endpoints"]["create"]["facts"]["tag"] = json!({"in": "body"});
    assert!(
        matches!(changed(&notes(), &fact).as_slice(), [Change::Endpoint { facts, .. }] if facts.contains_key("tag"))
    );
}

#[test]
fn removals_wait_for_no_one() {
    let mut fewer = notes();
    fewer["connectors"][0]["endpoints"]["create"]["facts"]
        .as_object_mut()
        .unwrap()
        .remove("folder");
    let found = changed(&notes(), &fewer);
    // A fact removed changes the endpoint, which waits as it now is; nothing waits for the removal.
    assert!(matches!(found.as_slice(), [Change::Endpoint { .. }]));
    let mut no_tool = notes();
    no_tool["tools"] = json!([]);
    assert_eq!(changed(&notes(), &no_tool), []);
}

#[test]
fn a_version_state_reads_back() {
    for state in VersionState::ALL {
        assert_eq!(VersionState::parse(state.as_str()), Some(state));
    }
    assert_eq!(VersionState::parse("running"), None);
}
