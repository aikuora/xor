//! Every contract under `contracts/` is consistent: the folder keeps its layout, each `$ref`
//! resolves inside its own document or a published JSON Schema beside it, each example of a schema
//! conforms to it, and what is published accepts fields added later while what is internal refuses
//! any it does not know.

use std::fs;
use std::path::{Path, PathBuf};

use schema::{Schemas, contracts, references};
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

fn read(path: &Path) -> anyhow::Result<Value> {
    Ok(serde_json::from_str(&fs::read_to_string(path)?)?)
}

#[test]
fn the_contracts_exist() {
    assert_eq!(documents().unwrap().len(), 10);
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

/// Where a reference to another file may point: a published JSON Schema.
const PUBLISHED_SCHEMA: (&str, &str) = ("../external/", ".schema.json");

#[test]
fn every_reference_resolves_inside_its_document_or_a_published_schema() {
    for document in documents().unwrap() {
        let value = read(&document).unwrap();
        for reference in references(&value) {
            let (path, pointer) = reference.split_once('#').unwrap_or((&reference, ""));
            let target = if path.is_empty() {
                value.clone()
            } else {
                let (folder, format) = PUBLISHED_SCHEMA;
                assert!(
                    path.strip_prefix(folder)
                        .and_then(|name| name.strip_suffix(format))
                        .is_some_and(|name| !name.is_empty() && !name.contains('/')),
                    "{}: {reference} points into a file that is not a published schema",
                    document.display()
                );
                read(&document.parent().unwrap().join(path)).unwrap()
            };
            assert!(
                target.pointer(pointer).is_some(),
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

/// Every schema reached from `schema`, through `$ref` inside `document` or into a published schema
/// beside it in `folder`, `properties`, `items`, `oneOf`, `anyOf` and `allOf`.
fn reached(folder: &Path, document: &Value, schema: &Value, found: &mut Vec<Value>) {
    if found.contains(schema) {
        return;
    }
    if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
        // A reference that does not resolve fails
        // `every_reference_resolves_inside_its_document_or_a_published_schema`.
        let (path, pointer) = reference.split_once('#').unwrap_or((reference, ""));
        let other = (!path.is_empty()).then(|| read(&folder.join(path)).unwrap_or_default());
        let document = other.as_ref().unwrap_or(document);
        let target = document.pointer(pointer).unwrap_or(&Value::Null);
        return reached(folder, document, target, found);
    }
    found.push(schema.clone());
    for property in objects(&schema["properties"]) {
        reached(folder, document, property, found);
    }
    if let Some(items) = schema.get("items") {
        reached(folder, document, items, found);
    }
    for keyword in ["oneOf", "anyOf", "allOf"] {
        for choice in schema[keyword].as_array().into_iter().flatten() {
            reached(folder, document, choice, found);
        }
    }
}

/// Every schema the answers of the document in `folder` reach.
fn answers(folder: &Path, document: &Value) -> Vec<Value> {
    let mut found = Vec::new();
    for operation in objects(&document["paths"]).flat_map(objects) {
        for content in
            objects(&operation["responses"]).flat_map(|response| objects(&response["content"]))
        {
            reached(folder, document, &content["schema"], &mut found);
        }
    }
    found
}

fn closed(schema: &Value) -> bool {
    schema.get("additionalProperties") == Some(&Value::Bool(false))
}

/// The one published answer closed to fields added later, by its document and its schema: an
/// event's `data`, which holds only what its schema names, so that nothing holding content or
/// personal data enters it without the contract changing first.
const CLOSED_ANSWER: (&str, &str) = ("events.openapi.json", "EventData");

/// Whether `schema` of `document`'s answers is the one closed by design.
fn closed_by_design(document: &Path, value: &Value, schema: &Value) -> bool {
    let (file, name) = CLOSED_ANSWER;
    document.ends_with(file) && value["components"]["schemas"][name] == *schema
}

#[test]
fn published_answers_accept_unknown_fields() {
    let mut checked = 0;
    for document in documents().unwrap() {
        let value = read(&document).unwrap();
        let folder = document.parent().unwrap();
        if folder.ends_with("external") {
            for schema in answers(folder, &value) {
                assert!(
                    !closed(&schema) || closed_by_design(&document, &value, &schema),
                    "{}: an answer refuses unknown fields: {schema}",
                    document.display()
                );
                checked += 1;
            }
        } else {
            let mut found = Vec::new();
            for schema in objects(&value["components"]["schemas"]) {
                reached(folder, &value, schema, &mut found);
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
