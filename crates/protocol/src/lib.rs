//! The wire types of the internal contracts in `contracts/internal/`, one per schema, shared by
//! every unit that provides or consumes it so the two sides cannot drift apart. Each reads only
//! its schema's fields and reads and writes every example of it unchanged; checking what the
//! values mean is the receiving unit's job, helped by `is_uuid` for the format every id shares.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `signed-request` `Request`: the request for one exact call, issued by `conductor`. Not signed
/// yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub project_id: String,
    pub run_id: String,
    pub connector: String,
    pub method: String,
    pub path: String,
}

/// `signed-request` `Call`: a run's call, its request and the body to send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Call {
    pub request: Request,
    pub body: String,
}

/// `signed-request` `Answer`: the external system's answer, as `egress` gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    pub status: u16,
    pub body: String,
}

/// `signed-request` `Error`, the error body of every internal contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Error {
    pub error: String,
}

/// `record` `Recorded`: the entry written before the call may leave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recorded {
    pub entry_id: i64,
}

/// `credential` `CredentialRequest`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialRequest {
    pub request: Request,
}

/// `credential` `Credential`. It never derives `Debug`, so it cannot be printed whole.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Credential {
    pub secret: String,
}

/// `work` `Work`: one run handed out to `sandbox`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Work {
    pub run_id: String,
    pub tool: String,
    pub input: Value,
    pub request: Request,
}

/// `work` `RunResult`: how a run ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RunResult {
    pub outcome: String,
    pub output: String,
    pub startup_micros: u64,
}

/// Whether `text` is a UUID in the 8-4-4-4-12 hexadecimal form, in any case, as every id in the
/// internal contracts is.
#[must_use]
pub fn is_uuid(text: &str) -> bool {
    let groups: Vec<&str> = text.split('-').collect();
    groups.len() == 5
        && groups.iter().zip([8, 4, 4, 4, 12]).all(|(group, length)| {
            group.len() == length && group.chars().all(|digit| digit.is_ascii_hexdigit())
        })
}

#[cfg(test)]
mod tests {
    use schema::round_trip;

    use super::*;

    #[test]
    fn every_type_reads_and_writes_its_examples_unchanged() {
        let signed = "internal/signed-request.openapi.json";
        round_trip::<Request>(signed, "Request").unwrap();
        round_trip::<Call>(signed, "Call").unwrap();
        round_trip::<Answer>(signed, "Answer").unwrap();
        round_trip::<Error>(signed, "Error").unwrap();
        round_trip::<Recorded>("internal/record.openapi.json", "Recorded").unwrap();
        let credential = "internal/credential.openapi.json";
        round_trip::<CredentialRequest>(credential, "CredentialRequest").unwrap();
        round_trip::<Credential>(credential, "Credential").unwrap();
        round_trip::<Work>("internal/work.openapi.json", "Work").unwrap();
        round_trip::<RunResult>("internal/work.openapi.json", "RunResult").unwrap();
    }
}
