//! The project format's JSON Schema, `contracts/external/project.schema.json`, generated from the
//! domain's types with its own version.

use super::super::domain::{FORMAT, Manifest};

/// The schema's version, set here and never taken from the crate's; its major is the format a
/// manifest names.
const SCHEMA_VERSION: &str = "1.1.0";

pub fn project_schema() -> String {
    let mut schema = schemars::schema_for!(Manifest);
    schema.insert("x-version".to_owned(), SCHEMA_VERSION.into());
    serde_json::to_string_pretty(&schema).unwrap()
}

#[test]
fn the_format_is_the_schema_versions_major() {
    assert_eq!(
        SCHEMA_VERSION.split('.').next(),
        Some(FORMAT.to_string().as_str())
    );
}

#[test]
fn the_committed_schema_holds_its_example_and_refuses_unknown_fields() {
    let document = schema::contracts().join("external/project.schema.json");
    let written: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&document).unwrap()).unwrap();
    let example = &written["examples"][0];
    let mut schemas = schema::Schemas::default();
    assert_eq!(
        schemas.validate(&document, "#", example).unwrap(),
        Vec::<String>::new()
    );
    let mut surprise = example.clone();
    surprise["connectors"][0]["endpoints"]["create"]["surprise"] = true.into();
    let refused = schemas.validate(&document, "#", &surprise).unwrap();
    assert_ne!(refused, Vec::<String>::new());
}
