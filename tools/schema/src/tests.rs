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
        (json!({"text": "hi"}), "`id` is required"),
        (
            json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": 3}),
            "expected string",
        ),
        (json!({"id": "not-a-uuid", "text": "hi"}), "is not a UUID"),
        (
            json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": "too long"}),
            "out of bounds",
        ),
        (
            json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": "hi", "kind": "long"}),
            "allowed values",
        ),
        (
            json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": "hi", "size": 0}),
            "out of bounds",
        ),
        (
            json!({"id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "text": "hi", "extra": 1}),
            "`extra` is not allowed",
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
fn a_reference_to_another_file_is_followed() {
    let pointer = json!({"components": {"schemas": {"Wrapper": {
        "type": "object",
        "properties": {"note": {"$ref": "../b/a.json#/components/schemas/Note"}}
    }}}});
    let folder = folder(&[("b/a.json", note()), ("c/w.json", pointer)]);
    let found = Schemas::default()
        .validate(
            &folder.join("c/w.json"),
            "#/components/schemas/Wrapper",
            &json!({"note": {"text": "hi"}}),
        )
        .unwrap();
    assert_eq!(found, vec!["$.note: `id` is required".to_owned()]);
}

#[test]
fn an_unsupported_keyword_or_format_is_reported() {
    let document = json!({"s": {"type": "string", "pattern": "a", "format": "email"}});
    let folder = folder(&[("a.json", document)]);
    let found = Schemas::default()
        .validate(&folder.join("a.json"), "#/s", &json!("x"))
        .unwrap();
    assert!(
        found
            .iter()
            .any(|violation| violation.contains("unsupported keyword `pattern`"))
    );
    assert!(
        found
            .iter()
            .any(|violation| violation.contains("unsupported format `email`"))
    );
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
