//! Every contract under `contracts/` is consistent: the folder keeps its layout, each `$ref`
//! resolves, and each example of a schema conforms to it, so the examples the units' contract tests
//! read are valid instances.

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
fn every_reference_resolves() {
    let mut schemas = Schemas::default();
    for document in documents().unwrap() {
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
