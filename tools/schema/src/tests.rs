use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

use super::Schemas;

static FOLDERS: AtomicUsize = AtomicUsize::new(0);

/// Writes each document into a fresh folder and returns that folder.
fn folder(documents: &[(&str, Value)]) -> PathBuf {
    let folder = std::env::temp_dir().join(format!(
        "schema-tests-{}-{}",
        std::process::id(),
        FOLDERS.fetch_add(1, Ordering::Relaxed)
    ));
    for (name, document) in documents {
        let path = folder.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, document.to_string()).unwrap();
    }
    folder
}

fn note() -> Value {
    json!({"components": {"schemas": {"Note": {
        "type": "object",
        "additionalProperties": false,
        "required": ["id", "text"],
        "properties": {
            "id": {"type": "string", "format": "uuid"},
            "text": {"type": "string", "maxLength": 5},
            "kind": {"type": "string", "enum": ["short"]},
            "size": {"type": "integer", "minimum": 1}
        }
    }}}})
}

fn violations(value: &Value) -> Vec<String> {
    let folder = folder(&[("a.json", note())]);
    Schemas::default()
        .validate(&folder.join("a.json"), "#/components/schemas/Note", value)
        .unwrap()
}

#[test]
fn a_conforming_value_has_no_violation() {
    let value = json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": "hi", "kind": "short", "size": 2});
    assert_eq!(violations(&value), Vec::<String>::new());
}

#[test]
fn each_broken_rule_is_reported() {
    let cases = [
        (json!({"text": "hi"}), "\"id\" is a required property"),
        (
            json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": 3}),
            "is not of type \"string\"",
        ),
        (
            json!({"id": "not-a-uuid", "text": "hi"}),
            "is not a \"uuid\"",
        ),
        (
            json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": "too long"}),
            "longer than 5 characters",
        ),
        (
            json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": "hi", "kind": "long"}),
            "is not one of",
        ),
        (
            json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": "hi", "size": 0}),
            "less than the minimum",
        ),
        (
            json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": "hi", "extra": 1}),
            "'extra' was unexpected",
        ),
    ];
    for (value, expected) in cases {
        let found = violations(&value);
        assert!(
            found.iter().any(|violation| violation.contains(expected)),
            "{value}: expected `{expected}` in {found:?}"
        );
    }
}

#[test]
fn a_violation_names_where_it_is() {
    let found = violations(&json!({"id": "nope", "text": "hi"}));
    assert_eq!(found, vec!["$/id: \"nope\" is not a \"uuid\"".to_owned()]);
}

#[test]
fn keywords_and_formats_beyond_the_contracts_own_are_checked() {
    let document = json!({"s": {
        "type": "array",
        "prefixItems": [{"type": "string", "pattern": "^a", "format": "email"}]
    }});
    let folder = folder(&[("a.json", document)]);
    let mut schemas = Schemas::default();
    let file = folder.join("a.json");
    let valid = schemas.validate(&file, "#/s", &json!(["a@example.com"]));
    assert_eq!(valid.unwrap(), Vec::<String>::new());
    for broken in [
        json!(["b@example.com"]),
        json!(["a-not-an-email"]),
        json!([3]),
    ] {
        assert!(
            !schemas.validate(&file, "#/s", &broken).unwrap().is_empty(),
            "{broken}"
        );
    }
}

#[test]
fn a_pointer_through_a_path_with_parameters_resolves() {
    let document = json!({"paths": {"/v1/{id}": {"get": {"responses": {"200": {
        "content": {"application/json": {"schema": {"type": "integer"}}}
    }}}}}});
    let folder = folder(&[("a.json", document)]);
    let pointer = "#/paths/~1v1~1{id}/get/responses/200/content/application~1json/schema";
    let mut schemas = Schemas::default();
    let file = folder.join("a.json");
    assert_eq!(
        schemas.validate(&file, pointer, &json!(1)).unwrap(),
        Vec::<String>::new()
    );
    assert_eq!(
        schemas.validate(&file, pointer, &json!("1")).unwrap().len(),
        1
    );
}

fn wrapper(reference: &str) -> Value {
    json!({"components": {"schemas": {"Wrapper": {
        "type": "object",
        "properties": {"note": {"$ref": reference}}
    }}}})
}

#[test]
fn a_reference_to_a_file_beside_the_document_resolves() {
    let wrapper = wrapper("../b/a.json#/components/schemas/Note");
    let folder = folder(&[("b/a.json", note()), ("c/w.json", wrapper)]);
    let mut schemas = Schemas::default();
    let file = folder.join("c/w.json");
    let pointer = "#/components/schemas/Wrapper";
    let note = json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": "hi"});
    let valid = schemas.validate(&file, pointer, &json!({"note": note}));
    assert_eq!(valid.unwrap(), Vec::<String>::new());
    let broken = schemas.validate(&file, pointer, &json!({"note": {"text": "hi"}}));
    assert_eq!(broken.unwrap().len(), 1);
}

#[test]
fn a_reference_to_a_missing_file_is_an_error() {
    let wrapper = wrapper("../b/missing.json#/components/schemas/Note");
    let folder = folder(&[("c/w.json", wrapper)]);
    let result = Schemas::default().validate(
        &folder.join("c/w.json"),
        "#/components/schemas/Wrapper",
        &json!({"note": {}}),
    );
    assert!(result.is_err());
}

#[test]
fn a_reference_that_does_not_resolve_is_an_error() {
    let folder = folder(&[("a.json", note())]);
    let result = Schemas::default().validate(
        &folder.join("a.json"),
        "#/components/schemas/Missing",
        &json!({}),
    );
    assert!(result.is_err());
}
