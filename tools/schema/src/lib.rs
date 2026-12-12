//! Validates JSON values against the schemas of `contracts/`, which use only a small subset of
//! JSON Schema. A keyword outside that subset is reported, never ignored, so a schema can never
//! promise more than the contract tests check.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

mod documents;
mod served;
#[cfg(test)]
mod tests;

pub use documents::{committed, declared};
pub use served::{Operation, Served};

/// The keywords this validator understands; `examples`, `description`, `title` only document.
const KEYWORDS: [&str; 15] = [
    "$ref",
    "type",
    "enum",
    "properties",
    "required",
    "additionalProperties",
    "minLength",
    "maxLength",
    "minimum",
    "maximum",
    "format",
    "items",
    "examples",
    "description",
    "title",
];

/// Why a schema could not be used.
#[derive(Debug, thiserror::Error)]
pub enum SchemaError {
    #[error("cannot read {path}: {source}")]
    Read {
        path: String,
        source: std::io::Error,
    },
    #[error("{path} is not JSON: {source}")]
    Json {
        path: String,
        source: serde_json::Error,
    },
    #[error("{0} does not resolve")]
    Unresolved(String),
}

/// The folder of the contracts, `contracts/` at the repository's root.
#[must_use]
pub fn contracts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contracts")
}

/// The contract test of a wire type: `T` reads every example of the schema `name` in the contract
/// `file` (relative to `contracts/`) and writes it back unchanged. The first example that does not
/// is the error.
///
/// # Errors
///
/// When the schema cannot be read, has no example, or an example does not round-trip.
pub fn round_trip<T: DeserializeOwned + Serialize>(file: &str, name: &str) -> Result<(), String> {
    let path = contracts().join(file);
    let schema = Schemas::default()
        .resolve(&path, &format!("#/components/schemas/{name}"))
        .map_err(|error| error.to_string())?;
    let examples = schema["examples"].as_array().cloned().unwrap_or_default();
    if examples.is_empty() {
        return Err(format!("{file} {name} has no example"));
    }
    for example in examples {
        let typed: T = serde_json::from_value(example.clone())
            .map_err(|error| format!("{file} {name}: {error} reading {example}"))?;
        let written = serde_json::to_value(&typed).map_err(|error| error.to_string())?;
        if written != example {
            return Err(format!("{file} {name}: wrote {written} for {example}"));
        }
    }
    Ok(())
}

/// The contract documents read so far, by path, so a `$ref` to another file reads it once.
#[derive(Default)]
pub struct Schemas {
    documents: HashMap<PathBuf, Value>,
}

impl Schemas {
    /// Every place where `value` breaks the schema at `pointer` (such as
    /// `#/components/schemas/Call`) of the document `file`; empty when it conforms.
    ///
    /// # Errors
    ///
    /// When a document cannot be read or parsed, or a reference does not resolve.
    pub fn validate(
        &mut self,
        file: &Path,
        pointer: &str,
        value: &Value,
    ) -> Result<Vec<String>, SchemaError> {
        let schema = self.resolve(file, pointer)?;
        let mut checker = Checker {
            schemas: self,
            violations: Vec::new(),
        };
        checker.check(file, &schema, value, "$")?;
        Ok(checker.violations)
    }

    /// The schema at `pointer` of `file`.
    ///
    /// # Errors
    ///
    /// When the document cannot be read or parsed, or the pointer names nothing.
    pub fn resolve(&mut self, file: &Path, pointer: &str) -> Result<Value, SchemaError> {
        let document = self.document(file)?;
        document
            .pointer(pointer.trim_start_matches('#'))
            .cloned()
            .ok_or_else(|| SchemaError::Unresolved(format!("{}{pointer}", file.display())))
    }

    /// The file and pointer a `$ref` names, relative to the file it appears in.
    #[must_use]
    pub fn target(file: &Path, reference: &str) -> (PathBuf, String) {
        let (relative, pointer) = reference.split_once('#').unwrap_or((reference, ""));
        let target = if relative.is_empty() {
            file.to_path_buf()
        } else {
            file.parent().unwrap_or(Path::new(".")).join(relative)
        };
        (target, format!("#{pointer}"))
    }

    fn document(&mut self, file: &Path) -> Result<&Value, SchemaError> {
        let key = file.to_path_buf();
        if !self.documents.contains_key(&key) {
            let path = file.display().to_string();
            let text = fs::read_to_string(file).map_err(|source| SchemaError::Read {
                path: path.clone(),
                source,
            })?;
            let value = serde_json::from_str(&text).map_err(|source| SchemaError::Json {
                path: path.clone(),
                source,
            })?;
            self.documents.insert(key.clone(), value);
        }
        self.documents
            .get(&key)
            .ok_or_else(|| SchemaError::Unresolved(file.display().to_string()))
    }
}

/// One validation in progress: the documents it reads and what it found so far.
struct Checker<'a> {
    schemas: &'a mut Schemas,
    violations: Vec<String>,
}

impl Checker<'_> {
    fn check(
        &mut self,
        file: &Path,
        schema: &Value,
        value: &Value,
        at: &str,
    ) -> Result<(), SchemaError> {
        let Some(schema) = schema.as_object() else {
            self.violations
                .push(format!("{at}: the schema is not an object"));
            return Ok(());
        };
        if let Some(reference) = schema.get("$ref").and_then(Value::as_str) {
            let (target, pointer) = Schemas::target(file, reference);
            let resolved = self.schemas.resolve(&target, &pointer)?;
            return self.check(&target, &resolved, value, at);
        }
        for keyword in schema
            .keys()
            .filter(|key| !KEYWORDS.contains(&key.as_str()))
        {
            self.violations
                .push(format!("{at}: unsupported keyword `{keyword}`"));
        }
        check_scalar(schema, value, at, &mut self.violations);
        if let (Some(object), true) = (value.as_object(), schema.contains_key("properties")) {
            self.check_object(file, schema, object, at)?;
        }
        if let (Some(items), Some(array)) = (schema.get("items"), value.as_array()) {
            for (index, item) in array.iter().enumerate() {
                self.check(file, items, item, &format!("{at}[{index}]"))?;
            }
        }
        Ok(())
    }

    fn check_object(
        &mut self,
        file: &Path,
        schema: &Map<String, Value>,
        object: &Map<String, Value>,
        at: &str,
    ) -> Result<(), SchemaError> {
        let empty = Map::new();
        let properties = schema
            .get("properties")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        let required = schema.get("required").and_then(Value::as_array);
        for name in required.into_iter().flatten().filter_map(Value::as_str) {
            if !object.contains_key(name) {
                self.violations.push(format!("{at}: `{name}` is required"));
            }
        }
        let closed = schema.get("additionalProperties") == Some(&Value::Bool(false));
        for (name, field) in object {
            match properties.get(name) {
                Some(property) => {
                    self.check(file, property, field, &format!("{at}.{name}"))?;
                }
                None if closed => self
                    .violations
                    .push(format!("{at}: `{name}` is not allowed")),
                None => {}
            }
        }
        Ok(())
    }
}

/// `type`, `enum`, lengths, bounds and the `uuid` format.
fn check_scalar(
    schema: &Map<String, Value>,
    value: &Value,
    at: &str,
    violations: &mut Vec<String>,
) {
    if let Some(expected) = schema.get("type") {
        let names: Vec<&str> = match expected {
            Value::Array(names) => names.iter().filter_map(Value::as_str).collect(),
            other => other.as_str().into_iter().collect(),
        };
        if !names.iter().any(|name| is_type(value, name)) {
            violations.push(format!("{at}: expected {}", names.join(" or ")));
        }
    }
    if let Some(allowed) = schema.get("enum").and_then(Value::as_array)
        && !allowed.contains(value)
    {
        violations.push(format!("{at}: {value} is not one of the allowed values"));
    }
    if let Some(text) = value.as_str() {
        check_text(schema, text, at, violations);
    }
    if let Some(number) = value.as_f64() {
        let below = schema
            .get("minimum")
            .and_then(Value::as_f64)
            .is_some_and(|min| number < min);
        let above = schema
            .get("maximum")
            .and_then(Value::as_f64)
            .is_some_and(|max| number > max);
        if below || above {
            violations.push(format!("{at}: {number} is out of bounds"));
        }
    }
}

fn check_text(schema: &Map<String, Value>, text: &str, at: &str, violations: &mut Vec<String>) {
    let length = u64::try_from(text.chars().count()).unwrap_or(u64::MAX);
    let short = schema
        .get("minLength")
        .and_then(Value::as_u64)
        .is_some_and(|min| length < min);
    let long = schema
        .get("maxLength")
        .and_then(Value::as_u64)
        .is_some_and(|max| length > max);
    if short || long {
        violations.push(format!("{at}: its length {length} is out of bounds"));
    }
    match schema.get("format").and_then(Value::as_str) {
        Some("uuid") if !is_uuid(text) => violations.push(format!("{at}: `{text}` is not a UUID")),
        Some("uuid") | None => {}
        Some(other) => violations.push(format!("{at}: unsupported format `{other}`")),
    }
}

fn is_type(value: &Value, name: &str) -> bool {
    match name {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => false,
    }
}

/// The textual form of a UUID: 8-4-4-4-12 hexadecimal digits.
fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(group, length)| {
            group.len() == length && group.chars().all(|c| c.is_ascii_hexdigit())
        })
}
