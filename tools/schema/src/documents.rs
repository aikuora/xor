//! The two checks every unit that generates a contract runs: its documents are the committed
//! files, and each answer its routes give is one its document declares.

use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::{Schemas, contracts};

/// Set to write the generated documents instead of comparing them, as `moon run repo:contracts`
/// does.
const UPDATE: &str = "UPDATE_CONTRACTS";
/// The only media type the contracts' answers use.
const JSON: &str = "application~1json";

/// The contract test of a generated document: `document`, with a final newline, must equal
/// `contracts/<file>` byte for byte. With `UPDATE_CONTRACTS=1`, it writes the file instead.
///
/// # Errors
///
/// When the file differs from `document`, or cannot be read or written.
pub fn committed(file: &str, document: &str) -> Result<(), String> {
    let path = contracts().join(file);
    let generated = format!("{document}\n");
    if std::env::var_os(UPDATE).is_some_and(|value| value == "1") {
        return fs::write(&path, generated).map_err(|error| format!("contracts/{file}: {error}"));
    }
    same(&path, &generated).map_err(|error| format!("contracts/{file} {error}"))
}

/// Whether the file at `path` holds exactly `generated`.
fn same(path: &Path, generated: &str) -> Result<(), String> {
    let written = fs::read_to_string(path).map_err(|error| format!("cannot be read: {error}"))?;
    if written == generated {
        Ok(())
    } else {
        Err("is not what the code generates; run `moon run repo:contracts`".to_owned())
    }
}

/// Whether an answer of the operation `method path` of `contracts/<file>` is one the contract
/// declares: the operation lists `status`, and `body` conforms to that status's JSON schema, or is
/// empty when the status declares no content. `path` is as the document names it, such as
/// `/v1/projects/{project_id}/tool-calls`.
///
/// # Errors
///
/// When the contract does not declare the answer; the message says why.
pub fn declared(
    file: &str,
    method: &str,
    path: &str,
    status: u16,
    body: &[u8],
) -> Result<(), String> {
    let document = contracts().join(file);
    let operation = format!("{} {path}", method.to_uppercase());
    let response = format!(
        "#/paths/{}/{}/responses/{status}",
        path.replace('~', "~0").replace('/', "~1"),
        method.to_lowercase()
    );
    let mut schemas = Schemas::default();
    let declared = schemas
        .resolve(&document, &response)
        .map_err(|_| format!("{file}: {operation} does not declare {status}"))?;
    if declared
        .pointer(&format!("/content/{JSON}/schema"))
        .is_none()
    {
        return if body.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "{file}: {operation} {status} declares no body, but answered {}",
                String::from_utf8_lossy(body)
            ))
        };
    }
    let value: Value = serde_json::from_slice(body).map_err(|error| {
        format!(
            "{file}: {operation} {status} answered a body that is not JSON ({error}): {}",
            String::from_utf8_lossy(body)
        )
    })?;
    let violations = schemas
        .validate(
            &document,
            &format!("{response}/content/{JSON}/schema"),
            &value,
        )
        .map_err(|error| error.to_string())?;
    if violations.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{file}: {operation} {status} answered {value}: {violations:?}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::same;
    use crate::contracts;

    #[test]
    fn a_document_must_equal_its_committed_file() {
        let path = contracts().join("internal/record.openapi.json");
        let written = fs::read_to_string(&path).unwrap();
        same(&path, &written).unwrap();
        // Any edit, here a renamed key, so the test does not depend on the document's version.
        let refused = same(&path, &written.replacen("\"info\"", "\"information\"", 1)).unwrap_err();
        assert!(refused.contains("moon run repo:contracts"), "{refused}");
        assert!(same(&path, &format!("{written}\n")).is_err());
    }
}
