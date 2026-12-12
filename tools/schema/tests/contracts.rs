//! Every contract under `contracts/` is consistent: the folder keeps its layout, each `$ref`
//! resolves inside its own document, each example of a schema conforms to it, and what is
//! published accepts fields added later while what is internal refuses any it does not know.

use std::fs;
use std::path::{Path, PathBuf};

use schema::{Schemas, contracts};
use serde_json::Value;

/// The folders of `contracts/`: what each release publishes, and what is never published.
const FOLDERS: [&str; 2] = ["external", "internal"];
/// Each contract file is `<contract>.<format>`, in one of these formats.
const FORMATS: [&str; 4] = [".openapi.json", ".asyncapi.json", ".schema.json", ".wit"];

/// Every file of the two folders of `contracts/`.
fn files() -> anyhow::Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for folder in FOLDERS {
        for entry in fs::read_dir(contracts().join(folder))? {
            found.push(entry?.path());
        }
    }
    Ok(found)
}

/// Every `.openapi.json` document.
fn documents() -> anyhow::Result<Vec<PathBuf>> {
    Ok(files()?
        .into_iter()
        .filter(|path| path.to_string_lossy().ends_with(".openapi.json"))
        .collect())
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
    assert_eq!(documents().unwrap().len(), 5);
}

#[test]
fn contracts_are_two_flat_folders_of_named_files() {
    for entry in fs::read_dir(contracts()).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.is_dir() {
            assert!(
                FOLDERS.contains(&name.as_str()),
                "contracts/{name} is not a contracts folder"
            );
        } else {
            assert_eq!(
                name, "README.md",
                "contracts/{name} belongs in external/ or internal/"
            );
        }
    }
    for path in files().unwrap() {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            path.is_file(),
            "{} is a folder inside a contracts folder",
            path.display()
        );
        let contract = FORMATS.iter().find_map(|format| name.strip_suffix(format));
        assert!(
            contract.is_some_and(|contract| !contract.is_empty() && !contract.contains('.')),
            "{name} is not named <contract>.<format>"
        );
    }
}

#[test]
fn every_reference_resolves_inside_its_document() {
    for document in documents().unwrap() {
        let value = read(&document).unwrap();
        let mut found = Vec::new();
        references(&value, &mut found);
        for reference in found {
            let pointer = reference.strip_prefix('#').unwrap_or_else(|| {
                panic!(
                    "{}: {reference} points into another file",
                    document.display()
                )
            });
            assert!(
                value.pointer(pointer).is_some(),
                "{}: {reference} does not resolve",
                document.display()
            );
        }
    }
}

#[test]
fn every_example_conforms_to_its_schema() {
    let mut schemas = Schemas::default();
    let mut checked = 0;
    for document in documents().unwrap() {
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

fn objects(value: &Value) -> impl Iterator<Item = &Value> {
    value
        .as_object()
        .into_iter()
        .flat_map(serde_json::Map::values)
}

/// Every schema reached from `schema`, through `$ref` inside `document`, `properties`, `items`,
/// `oneOf`, `anyOf` and `allOf`.
fn reached(document: &Value, schema: &Value, found: &mut Vec<Value>) {
    if found.contains(schema) {
        return;
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        // A reference that does not resolve fails `every_reference_resolves_inside_its_document`.
        let target = document
            .pointer(reference.trim_start_matches('#'))
            .unwrap_or(&Value::Null);
        return reached(document, target, found);
    }
    found.push(schema.clone());
    for property in objects(&schema["properties"]) {
        reached(document, property, found);
    }
    if let Some(items) = schema.get("items") {
        reached(document, items, found);
    }
    for keyword in ["oneOf", "anyOf", "allOf"] {
        for choice in schema[keyword].as_array().into_iter().flatten() {
            reached(document, choice, found);
        }
    }
}

/// Every schema the document's answers reach.
fn answers(document: &Value) -> Vec<Value> {
    let mut found = Vec::new();
    for operation in objects(&document["paths"]).flat_map(objects) {
        for content in
            objects(&operation["responses"]).flat_map(|response| objects(&response["content"]))
        {
            reached(document, &content["schema"], &mut found);
        }
    }
    found
}

fn closed(schema: &Value) -> bool {
    schema.get("additionalProperties") == Some(&Value::Bool(false))
}

#[test]
fn published_answers_accept_unknown_fields() {
    let mut checked = 0;
    for document in documents().unwrap() {
        let value = read(&document).unwrap();
        let published = document
            .parent()
            .is_some_and(|folder| folder.ends_with("external"));
        if published {
            for schema in answers(&value) {
                assert!(
                    !closed(&schema),
                    "{}: an answer refuses unknown fields: {schema}",
                    document.display()
                );
                checked += 1;
            }
        } else {
            let mut found = Vec::new();
            for schema in objects(&value["components"]["schemas"]) {
                reached(&value, schema, &mut found);
            }
            for schema in found
                .iter()
                .filter(|schema| schema.get("properties").is_some())
            {
                assert!(
                    closed(schema),
                    "{}: accepts unknown fields: {schema}",
                    document.display()
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0);
}
