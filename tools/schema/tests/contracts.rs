//! Every contract under `contracts/` is consistent: each `$ref` resolves, and each example of a
//! schema conforms to it, so the examples the units' contract tests read are valid instances.

use std::fs;
use std::path::{Path, PathBuf};

use schema::Schemas;
use serde_json::Value;

fn contracts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts")
}

/// Every `openapi.json` under `folder`.
fn documents(folder: &Path) -> anyhow::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            found.extend(documents(&path)?);
        } else if path.file_name().is_some_and(|name| name == "openapi.json") {
            found.push(path);
        }
    }
    Ok(found)
}

fn references(value: &Value, found: &mut Vec<String>) {
    match value {
        Value::Object(object) => {
            if let Some(reference) = object.get("$ref").and_then(Value::as_str) {
                found.push(reference.to_owned());
            }
            object.values().for_each(|inner| references(inner, found));
        }
        Value::Array(items) => items.iter().for_each(|inner| references(inner, found)),
        _ => {}
    }
}

fn read(path: &Path) -> anyhow::Result<Value> {
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

#[test]
fn the_contracts_exist() {
    assert_eq!(documents(&contracts()).unwrap().len(), 5);
}

#[test]
fn every_reference_resolves() {
    let mut schemas = Schemas::default();
    for document in documents(&contracts()).unwrap() {
        let mut found = Vec::new();
        references(&read(&document).unwrap(), &mut found);
        for reference in found {
            let (target, pointer) = Schemas::target(&document, &reference);
            schemas
                .resolve(&target, &pointer)
                .unwrap_or_else(|error| panic!("{}: {error}", document.display()));
        }
    }
}

#[test]
fn every_example_conforms_to_its_schema() {
    let mut schemas = Schemas::default();
    let mut checked = 0;
    for document in documents(&contracts()).unwrap() {
        let value = read(&document).unwrap();
        let Some(named) = value
            .pointer("/components/schemas")
            .and_then(Value::as_object)
        else {
            continue;
        };
        for (name, schema) in named {
            let examples = schema.get("examples").and_then(Value::as_array);
            assert!(
                examples.is_some_and(|list| !list.is_empty()),
                "{name} has no example"
            );
            for example in examples.into_iter().flatten() {
                let pointer = format!("#/components/schemas/{name}");
                let violations = schemas.validate(&document, &pointer, example).unwrap();
                assert!(
                    violations.is_empty(),
                    "{}: {name}: {violations:?}",
                    document.display()
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0);
}
