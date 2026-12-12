//! Test support for the contracts of `contracts/`: validates JSON values against their schemas with
//! jsonschema, as JSON Schema Draft 2020-12, the dialect of `OpenAPI` 3.1, formats included; checks
//! that a generated document is the committed one and that a unit's answers are declared; and
//! serves a unit's router for those checks. A document holds every schema it uses, so a `$ref` to
//! another file does not resolve.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use jsonschema::Registry;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

mod documents;
mod served;
#[cfg(test)]
mod tests;

pub use documents::{committed, declared};
pub use served::{Operation, Served};

/// The name a document takes while it is validated.
const DOCUMENT: &str = "urn:contract";
/// The digits of a percent-encoded byte.
const HEX: &[u8; 16] = b"0123456789ABCDEF";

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
    #[error("{0}")]
    Invalid(String),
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

/// The contract documents read so far, by path.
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
    /// When the document cannot be read or parsed, or the schema is not valid or does not resolve.
    pub fn validate(
        &mut self,
        file: &Path,
        pointer: &str,
        value: &Value,
    ) -> Result<Vec<String>, SchemaError> {
        self.resolve(file, pointer)?;
        let invalid = |error: &dyn std::fmt::Display| {
            SchemaError::Invalid(format!("{}{pointer}: {error}", file.display()))
        };
        let registry = Registry::new()
            .add(DOCUMENT, self.document(file)?.clone())
            .and_then(jsonschema::RegistryBuilder::prepare)
            .map_err(|error| invalid(&error))?;
        let reference = json!({"$ref": format!("{DOCUMENT}{}", fragment(pointer))});
        let validator = jsonschema::draft202012::options()
            .with_registry(&registry)
            .should_validate_formats(true)
            .build(&reference)
            .map_err(|error| invalid(&error))?;
        Ok(validator
            .iter_errors(value)
            .map(|error| format!("${}: {error}", error.instance_path()))
            .collect())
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

/// `pointer`, a JSON pointer after `#`, as a URI fragment: every character a fragment may not hold
/// raw, such as the braces of a path parameter, is percent-encoded.
fn fragment(pointer: &str) -> String {
    let mut encoded = String::new();
    for character in pointer.chars() {
        if character.is_ascii_alphanumeric() || "#-._~!$&'()*+,;=:@/?".contains(character) {
            encoded.push(character);
        } else {
            let mut bytes = [0; 4];
            for byte in character.encode_utf8(&mut bytes).bytes() {
                encoded.push('%');
                encoded.push(char::from(HEX[usize::from(byte >> 4)]));
                encoded.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
    }
    encoded
}
