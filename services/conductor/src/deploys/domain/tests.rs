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

#[test]
fn a_refused_build_is_recorded_by_what_refused_it() {
    assert_eq!(BuildRefusal::Build.as_str(), "build");
    assert_eq!(BuildRefusal::Manifest.as_str(), "manifest");
}

/// The notes project with an agent that offers `add_note`, on a model of one provider.
fn agent() -> Value {
    let mut manifest = notes();
    manifest["tools"][0]["input"] = json!({
        "type": "object",
        "properties": {"text": {"type": "string", "minLength": 1}},
        "required": ["text"]
    });
    manifest["providers"] = json!([{"name": "anthropic", "kind": "anthropic"}]);
    manifest["models"] =
        json!([{"name": "standard", "provider": "anthropic", "id": "claude-sonnet-4-5"}]);
    manifest["agents"] = json!([{
        "name": "assistant",
        "description": "Keeps the user's notes.",
        "instructions": "Add a note when asked to.",
        "model": "standard",
        "tools": ["add_note"]
    }]);
    manifest
}

/// The refusal of `agent()` with `wrong` at `pointer`, which must contain `reason`.
fn refused_with(pointer: &str, wrong: Value, reason: &str) {
    let mut manifest = agent();
    let (parent, key) = pointer.rsplit_once('/').unwrap();
    match manifest.pointer_mut(parent).unwrap() {
        Value::Array(items) => items[key.parse::<usize>().unwrap()] = wrong,
        parent => parent[key] = wrong,
    }
    let refusal = refusal(&manifest);
    assert!(refusal.contains(reason), "{pointer}: {refusal}");
}

#[test]
fn providers_models_and_agents_are_read_with_their_defaults() {
    let manifest = parsed(&agent()).unwrap();
    assert_eq!(manifest.providers[0].kind, ProviderKind::Anthropic);
    assert_eq!(
        (manifest.models[0].output, manifest.models[0].reasoning),
        (8192, None)
    );
    assert_eq!(manifest.agents[0].tools, ["add_note"]);
    let (agent, model, provider) = running(&manifest, "assistant").unwrap();
    assert_eq!(
        (
            agent.name.as_str(),
            model.id.as_str(),
            provider.name.as_str()
        ),
        ("assistant", "claude-sonnet-4-5", "anthropic")
    );
    assert!(running(&manifest, "nobody").is_none());
    let mut without = notes();
    without["tools"][0]["input"] = json!({"type": "object"});
    assert_eq!(parsed(&without).unwrap().agents, []);
}

#[test]
fn malformed_agents_models_and_providers_are_refused_naming_the_reason() {
    refused_with(
        "/models/0/provider",
        json!("ghost"),
        "provider `ghost`, which the manifest does not declare",
    );
    refused_with(
        "/agents/0/model",
        json!("ghost"),
        "model `ghost`, which the manifest does not declare",
    );
    refused_with(
        "/agents/0/tools",
        json!(["add_note", "ghost"]),
        "tool `ghost`, which the manifest does not declare",
    );
    refused_with(
        "/providers/0/kind",
        json!("gemini"),
        "unknown variant `gemini`",
    );
    refused_with(
        "/models/0/reasoning",
        json!("extreme"),
        "unknown variant `extreme`",
    );
    refused_with(
        "/models/0/id",
        json!("claude/../admin?x=1"),
        "is not a model id",
    );
    refused_with("/models/0/id", json!("a".repeat(129)), "is not a model id");
    refused_with("/models/0/id", json!(""), "is not a model id");
    refused_with(
        "/providers/0/name",
        json!("Bad-Name"),
        "model provider name `Bad-Name`",
    );
    refused_with("/models/0/name", json!("Standard"), "model name `Standard`");
    refused_with("/agents/0/name", json!("an agent"), "agent name `an agent`");
    refused_with(
        "/agents/0/tools",
        json!(["add_note", "add_note"]),
        "offers the tool `add_note` twice",
    );
    refused_with("/tools/0/input", json!("text"), "invalid type");
    let mut no_input = agent();
    no_input["tools"][0]
        .as_object_mut()
        .unwrap()
        .remove("input");
    assert!(refusal(&no_input).contains("tool `add_note`, which declares no input schema"));
}

#[test]
fn two_providers_models_or_agents_with_one_name_are_refused_naming_it() {
    for list in ["providers", "models", "agents"] {
        let mut twice = agent();
        let first = twice[list][0].clone();
        twice[list].as_array_mut().unwrap().push(first);
        assert!(
            refusal(&twice).contains("is declared twice"),
            "{list}: {}",
            refusal(&twice)
        );
    }
}

#[test]
fn oversized_agent_declarations_are_refused_naming_their_limit() {
    refused_with(
        "/agents/0/description",
        json!("d".repeat(1025)),
        "1 to 1024 characters",
    );
    refused_with("/agents/0/description", json!(""), "1 to 1024 characters");
    refused_with(
        "/agents/0/instructions",
        json!("i".repeat(32 * 1024 + 1)),
        "1 to 32768 bytes",
    );
    refused_with("/agents/0/instructions", json!(""), "1 to 32768 bytes");
    refused_with("/models/0/output", json!(65_537), "1 to 65536");
    refused_with("/models/0/output", json!(0), "1 to 65536");
    refused_with(
        "/tools/0/input/description",
        json!("x".repeat(16 * 1024)),
        "at most 16384 are allowed",
    );
    let mut at_limits = agent();
    at_limits["agents"][0]["description"] = json!("é".repeat(1024));
    at_limits["agents"][0]["instructions"] = json!("i".repeat(32 * 1024));
    at_limits["models"][0]["output"] = json!(65_536);
    at_limits["models"][0]["id"] = json!(format!("a{}", "._:-".repeat(31)) + "bcd");
    assert!(parsed(&at_limits).is_ok(), "{}", refusal(&at_limits));
    let mut providers = agent();
    providers["providers"] = (0..17)
        .map(|index| json!({"name": format!("p{index}"), "kind": "openai"}))
        .collect();
    providers["models"][0]["provider"] = json!("p0");
    assert!(
        refusal(&providers).contains("17 model providers; at most 16"),
        "{}",
        refusal(&providers)
    );
    let mut agents = agent();
    agents["agents"] = renamed(&agents["agents"][0], "agent", 17);
    assert!(
        refusal(&agents).contains("17 agents; at most 16"),
        "{}",
        refusal(&agents)
    );
    let mut offered = agent();
    offered["tools"] = renamed(&offered["tools"][0], "tool", 65);
    offered["agents"][0]["tools"] = (0..65)
        .map(|index| json!(format!("tool_{index}")))
        .collect();
    assert!(
        refusal(&offered).contains("offers 65 tools; at most 64"),
        "{}",
        refusal(&offered)
    );
}

/// `count` copies of `each`, named `<prefix>_<index>`.
fn renamed(each: &Value, prefix: &str, count: usize) -> Value {
    (0..count)
        .map(|index| {
            let mut copy = each.clone();
            copy["name"] = json!(format!("{prefix}_{index}"));
            copy
        })
        .collect()
}

#[test]
fn a_manifest_over_its_size_is_refused_naming_the_limit_though_each_field_is_within_its_own() {
    let mut many = agent();
    let model = many["models"][0].clone();
    // Models have no count limit of their own, so only the manifest's size stops these.
    many["models"] = renamed(&model, "model", 2600);
    many["agents"][0]["model"] = json!("model_0");
    for each in many["models"].as_array_mut().unwrap() {
        each["id"] = json!("a".repeat(100));
    }
    let text = many.to_string();
    assert!(text.len() > protocol::MANIFEST_MAX_BYTES);
    assert_eq!(
        parse(&text).unwrap_err(),
        "the manifest is larger than 262144 bytes"
    );
    many["models"] = renamed(&model, "model", 1000);
    assert!(parsed(&many).is_ok(), "{}", refusal(&many));
}
