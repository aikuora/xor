//! The wire types of the internal contracts in `contracts/internal/`, one per schema, shared by
//! every unit that provides or consumes it so the two sides cannot drift apart. Each type declares
//! its own schema, examples included, from which the providers generate the contracts' documents;
//! each reads only its schema's fields, refuses any other, and reads and writes every example of
//! it unchanged. Checking what the values mean is the receiving unit's job, helped by `is_uuid` for
//! the format every id shares and `canonical` for the form a call's facts are in.

mod builds;
mod calls;
mod credentials;
mod facts;
mod model_call;
mod models;
mod oidc;
mod sealed;

pub use builds::{
    BUNDLE_MAX_BYTES, Build, BuildResult, COMPONENT_MAX_BYTES, COMPONENT_MEDIA_TYPE,
    MANIFEST_MAX_BYTES, ProjectsWithWork, REFUSAL_MAX_CHARS, is_sha256,
};
pub use calls::{
    AskedCall, CALL_BODY_MAX_BYTES, CALL_ENDPOINT_MAX_CHARS, CALL_MAX_BYTES, CALL_REFUSALS,
    CallDecision, ConnectorCallOutcome,
};
pub use credentials::{
    Credential, CredentialRequest, ISSUER_MAX_CHARS, ModelProvider, PROVIDER_NAME_MAX_CHARS,
    ProjectKey,
};
pub use facts::{FactsError, canonical};
pub use model_call::{
    MODEL_CALL_MAX_BYTES, MODEL_CALL_TOOLS_MAX, Message, ModelCall, ModelCallRequest, ModelLine,
    OUTPUT_TOKENS_MAX, Reasoning, Returned, TextPiece, Tool, ToolError, ToolFailed, ToolResult,
};
pub use models::{
    Choice, FINGERPRINT_MESSAGES_MAX, FailureCode, Fingerprint, Finish, ModelAnswer,
    ModelCallOutcome, ModelCallRecord, ModelFailure, OUTCOME_MAX_BYTES, Outcome, Usage,
};
pub use oidc::{
    CLIENT_ID_MAX_CHARS, CODE_MAX_CHARS, KID_MAX_CHARS, OidcProvider, OidcProviderRequest,
    OidcToken, OidcTokenRequest, REDIRECT_URI_MAX_CHARS, VERIFIER_MAX_CHARS, VERIFIER_MIN_CHARS,
};
pub use sealed::{
    ProviderKind, Purpose, SEALED_FORMAT, SEALED_MAX_BYTES, SEALED_SCHEMA_REF, Sealed, sealed_info,
};
use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use utoipa::openapi::schema::{Object, ObjectBuilder, Type};

/// The HTTP methods a request may name.
const METHODS: [&str; 5] = ["GET", "POST", "PUT", "PATCH", "DELETE"];
/// How a run's attempt may end: its tool returned or failed, a call waits for its approval, or a
/// replayed call differs from the step saved at its sequence.
pub const OUTCOMES: [&str; 4] = ["succeeded", "failed", "waiting", "diverged"];

/// The schema of a string that holds one of `values`, for a field whose values the receiving unit
/// checks itself.
#[must_use]
pub fn one_of(values: &[&str]) -> Object {
    ObjectBuilder::new()
        .schema_type(Type::String)
        .enum_values(Some(values.iter().copied()))
        .build()
}

fn methods() -> Object {
    one_of(&METHODS)
}

fn outcomes() -> Object {
    one_of(&OUTCOMES)
}

/// The request every example shares: the first call of a run, to the notes connector's `create`.
pub(crate) fn request_example() -> Value {
    serde_json::json!({
        "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
        "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "step_id": "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b",
        "sequence": 1,
        "connector": "notes",
        "endpoint": "create",
        "method": "POST",
        "path": "/notes",
        "declaration": {"body": ["text"]},
        "facts": "{\"text\":\"hello\"}"
    })
}

/// What an endpoint declares of the facts its calls carry, as `conductor` read a call's body with
/// it: the facts that travel in the body, the one place a run's call carries facts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"body": ["text"]})))]
pub struct Declaration {
    /// The name of each fact the endpoint declares in the body, the only fields a body may hold; at
    /// most 64, as many as an endpoint may declare.
    #[schema(max_items = 64)]
    pub body: BTreeSet<String>,
}

/// The request for one exact call of a run, issued by `conductor` when the run asks for it, naming
/// the step `conductor` saved for it, the call's sequence within the run, the endpoint's
/// declaration and the call's facts. Not signed yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!(request_example())))]
pub struct Request {
    #[schema(format = "uuid")]
    pub project_id: String,
    #[schema(format = "uuid")]
    pub run_id: String,
    /// The step the call is: the run's call of this sequence, as `conductor` saved it when the run
    /// first asked for it.
    #[schema(format = "uuid")]
    pub step_id: String,
    /// The call's place among the run's calls, from 1.
    #[schema(minimum = 1)]
    pub sequence: u32,
    #[schema(min_length = 1, max_length = 64)]
    pub connector: String,
    /// The endpoint's name within its connector, by which the tool calls it.
    #[schema(min_length = 1, max_length = 64)]
    pub endpoint: String,
    #[schema(schema_with = methods)]
    pub method: String,
    #[schema(min_length = 1, max_length = 1024)]
    pub path: String,
    /// The endpoint's declaration, as `conductor` read the call's body with it; absent for a Grant
    /// kept without one, which takes any field of the body as a fact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declaration: Option<Declaration>,
    /// The call's facts in canonical form, as its step keeps them, the empty text when it has none:
    /// for a write, the facts its person approved. Its body holds exactly these, and the body that
    /// leaves is built from them alone. At most 65,536 bytes of UTF-8, as its body.
    #[schema(max_length = 65536)]
    pub facts: String,
}

/// A run's call: its request and the body to send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({
    "request": request_example(),
    "body": "{\"text\":\"hello\"}"
})))]
pub struct Call {
    pub request: Request,
    /// At most 65,536 bytes of UTF-8.
    #[schema(max_length = 65536)]
    pub body: String,
}

/// The external system's answer, as `egress` gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"status": 201, "body": "{\"id\":1,\"text\":\"hello\"}"})))]
pub struct Answer {
    #[schema(minimum = 100, maximum = 599)]
    pub status: u16,
    pub body: String,
}

/// The error body of every internal contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"error": "not recorded"})))]
pub struct Error {
    pub error: String,
}

/// The record entry written before the call may leave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"entry_id": 42})))]
pub struct Recorded {
    #[schema(minimum = 1)]
    pub entry_id: i64,
}

/// One run handed out to `sandbox`: its tool, the input it runs with, and its version with the
/// SHA-256 of the component that version's build kept, which `sandbox` loads its tool from. Each
/// call the tool makes is asked for on its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({
        "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "tool": "add_note",
        "input": {"text": "hello"},
        "version_id": "7d1e0c52-3f9a-4b6e-9a0d-1c2b3d4e5f60",
        "component_sha256": "9f2c1d0e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f10"
    }),
    json!({
        "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "tool": "add_note",
        "input": {"text": "hello"}
    })
))]
pub struct Work {
    #[schema(format = "uuid")]
    pub run_id: String,
    #[schema(min_length = 1, max_length = 64)]
    pub tool: String,
    #[schema(value_type = Object)]
    pub input: Value,
    /// The run's version: the project's newest active version when the tool call was asked for.
    /// Absent for a run of a project with no version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub version_id: Option<String>,
    /// The SHA-256 of the component the version's build kept, in lowercase hexadecimal. Absent
    /// with no version, and for a version made active before its build kept a component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub component_sha256: Option<String>,
}

/// The output of a run whose tool returned more than `RunResult`'s `output` may hold: the run is
/// reported `failed` with it, and a turn gives its model `output_too_large`.
pub const OUTPUT_TOO_LARGE: &str = "the tool's output is too large";

/// How a run's attempt ended: its tool returned or failed, which ends the run; one of its calls
/// waits for its approval, which ends only the attempt; or a replayed call differed from the step
/// saved at its sequence, which ends the run with no new effect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"outcome": "succeeded", "output": "{\"id\":1,\"text\":\"hello\"}", "startup_micros": 1830, "run_micros": 48210}),
    json!({"outcome": "failed", "output": "the call could not be recorded", "startup_micros": 1910, "run_micros": 30120}),
    json!({"outcome": "waiting", "output": "", "startup_micros": 1790, "run_micros": 9050})
))]
pub struct RunResult {
    #[schema(schema_with = outcomes)]
    pub outcome: String,
    /// The tool's output, or why its run failed, waits or diverged; a tool that returned more is
    /// reported `failed` with `the tool's output is too large`.
    #[schema(max_length = 65536)]
    pub output: String,
    pub startup_micros: u64,
    /// The attempt's time in `sandbox`, from taking the run to its end, its start included.
    pub run_micros: u64,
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
    use serde::Serialize;
    use serde::de::DeserializeOwned;
    use utoipa::PartialSchema;

    use super::*;

    /// `T` reads every example its own schema declares and writes it back unchanged.
    #[test]
    fn the_work_contract_names_the_output_of_a_run_too_large_to_report() {
        let schema = serde_json::to_value(RunResult::schema()).unwrap();
        let description = schema["properties"]["output"]["description"]
            .as_str()
            .unwrap();
        assert!(description.contains(OUTPUT_TOO_LARGE));
    }

    fn declares_its_examples<T: PartialSchema + DeserializeOwned + Serialize>() {
        let schema = serde_json::to_value(T::schema()).unwrap();
        let examples = schema["examples"].as_array().unwrap();
        assert!(!examples.is_empty(), "{schema} has no example");
        for example in examples {
            let typed: T = serde_json::from_value(example.clone()).unwrap();
            assert_eq!(&serde_json::to_value(&typed).unwrap(), example);
        }
    }

    #[test]
    fn every_type_declares_examples_it_reads_and_writes_unchanged() {
        declares_its_examples::<Request>();
        declares_its_examples::<Declaration>();
        declares_its_examples::<Call>();
        declares_its_examples::<Answer>();
        declares_its_examples::<Error>();
        declares_its_examples::<Recorded>();
        declares_its_examples::<Fingerprint>();
        declares_its_examples::<ModelCallRecord>();
        declares_its_examples::<Choice>();
        declares_its_examples::<Usage>();
        declares_its_examples::<ModelAnswer>();
        declares_its_examples::<ModelFailure>();
        declares_its_examples::<ModelCallOutcome>();
        declares_its_examples::<ConnectorCallOutcome>();
        declares_its_examples::<Outcome>();
        declares_its_examples::<CredentialRequest>();
        declares_its_examples::<ModelProvider>();
        declares_its_examples::<Credential>();
        declares_its_examples::<ProjectKey>();
        declares_its_examples::<Work>();
        declares_its_examples::<AskedCall>();
        declares_its_examples::<CallDecision>();
        declares_its_examples::<RunResult>();
        declares_its_examples::<Build>();
        declares_its_examples::<BuildResult>();
        declares_its_examples::<ProjectsWithWork>();
        declares_its_examples::<OidcProviderRequest>();
        declares_its_examples::<OidcProvider>();
        declares_its_examples::<OidcTokenRequest>();
        declares_its_examples::<OidcToken>();
    }

    #[test]
    fn the_declared_limits_are_the_constants() {
        let limit = |schema: utoipa::openapi::RefOr<utoipa::openapi::schema::Schema>,
                     field: &str| {
            serde_json::to_value(schema).unwrap()["properties"][field]["maxLength"].as_u64()
        };
        let as_u64 = |value: usize| u64::try_from(value).ok();
        for (schema, field, most) in [
            (Build::schema(), "bundle", BUNDLE_MAX_BYTES),
            (AskedCall::schema(), "endpoint", CALL_ENDPOINT_MAX_CHARS),
            (AskedCall::schema(), "body", CALL_BODY_MAX_BYTES),
            (Call::schema(), "body", CALL_BODY_MAX_BYTES),
            (Request::schema(), "facts", CALL_BODY_MAX_BYTES),
            (BuildResult::schema(), "manifest", MANIFEST_MAX_BYTES),
            (BuildResult::schema(), "refusal", REFUSAL_MAX_CHARS),
        ] {
            assert_eq!(limit(schema, field), as_u64(most), "{field}");
        }
        let request = serde_json::to_value(CredentialRequest::schema()).unwrap();
        let issuer = request["oneOf"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|variant| variant["properties"]["issuer"]["maxLength"].as_u64());
        assert_eq!(issuer, as_u64(ISSUER_MAX_CHARS));
        assert_eq!(
            limit(ModelProvider::schema(), "name"),
            as_u64(PROVIDER_NAME_MAX_CHARS)
        );
        let fingerprint = serde_json::to_value(Fingerprint::schema()).unwrap();
        assert_eq!(
            fingerprint["properties"]["messages"]["maxItems"].as_u64(),
            as_u64(FINGERPRINT_MESSAGES_MAX)
        );
        assert_eq!(
            limit(OidcProviderRequest::schema(), "issuer"),
            as_u64(ISSUER_MAX_CHARS)
        );
        assert_eq!(
            limit(OidcProviderRequest::schema(), "kid"),
            as_u64(KID_MAX_CHARS)
        );
        for (field, chars) in [
            ("issuer", ISSUER_MAX_CHARS),
            ("client_id", CLIENT_ID_MAX_CHARS),
            ("code", CODE_MAX_CHARS),
            ("verifier", VERIFIER_MAX_CHARS),
            ("redirect_uri", REDIRECT_URI_MAX_CHARS),
        ] {
            assert_eq!(limit(OidcTokenRequest::schema(), field), as_u64(chars));
        }
        let token = serde_json::to_value(OidcTokenRequest::schema()).unwrap();
        assert_eq!(
            token["properties"]["verifier"]["minLength"].as_u64(),
            as_u64(VERIFIER_MIN_CHARS)
        );
    }

    #[test]
    fn a_provider_answer_and_a_token_answer_hold_objects_only() {
        for refused in [
            serde_json::json!({"authorization_endpoint": "https://a.example/auth", "key_set": []}),
            serde_json::json!({"authorization_endpoint": "https://a.example/auth", "key_set": {}, "surprise": 1}),
        ] {
            assert!(serde_json::from_value::<OidcProvider>(refused).is_err());
        }
        assert!(serde_json::from_value::<OidcToken>(serde_json::json!({"response": "t"})).is_err());
    }

    #[test]
    fn a_credential_request_names_its_purpose_and_refuses_unknown_fields() {
        let connector = serde_json::json!({"purpose": "connector", "request": request_example()});
        assert!(matches!(
            serde_json::from_value(connector.clone()).unwrap(),
            CredentialRequest::Connector { .. }
        ));
        let model = serde_json::json!({
            "purpose": "model",
            "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
            "provider": {"name": "main", "kind": "openai"}
        });
        assert_eq!(
            serde_json::from_value::<CredentialRequest>(model.clone()).unwrap(),
            CredentialRequest::Model {
                project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
                provider: ModelProvider {
                    name: "main".to_owned(),
                    kind: ProviderKind::Openai
                }
            }
        );
        let mut azure = model.clone();
        azure["provider"]["kind"] = "azure".into();
        let mut kindless = model.clone();
        kindless["provider"].as_object_mut().unwrap().remove("kind");
        let mut provider_surprise = model;
        provider_surprise["provider"]["endpoint"] = "https://elsewhere.example".into();
        for refused in [
            serde_json::json!({"request": request_example()}),
            serde_json::json!({"purpose": "model", "request": request_example()}),
            azure,
            kindless,
            provider_surprise,
            serde_json::json!({"purpose": "oidc-client", "request": request_example()}),
            {
                let mut surprise = connector;
                surprise["surprise"] = true.into();
                surprise
            },
        ] {
            assert!(
                serde_json::from_value::<CredentialRequest>(refused.clone()).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn every_type_reads_and_writes_its_examples_unchanged() {
        let signed = "internal/signed-request.openapi.json";
        round_trip::<Request>(signed, "Request").unwrap();
        round_trip::<Declaration>(signed, "Declaration").unwrap();
        round_trip::<Call>(signed, "Call").unwrap();
        round_trip::<Answer>(signed, "Answer").unwrap();
        round_trip::<Error>(signed, "Error").unwrap();
        let record = "internal/record.openapi.json";
        round_trip::<Recorded>(record, "Recorded").unwrap();
        round_trip::<ModelCallRecord>(record, "ModelCallRecord").unwrap();
        round_trip::<Fingerprint>(record, "Fingerprint").unwrap();
        round_trip::<Choice>(record, "Choice").unwrap();
        round_trip::<Usage>(record, "Usage").unwrap();
        round_trip::<ModelAnswer>(record, "ModelAnswer").unwrap();
        round_trip::<ModelFailure>(record, "ModelFailure").unwrap();
        round_trip::<ModelCallOutcome>(record, "ModelCallOutcome").unwrap();
        round_trip::<ConnectorCallOutcome>(record, "ConnectorCallOutcome").unwrap();
        round_trip::<Outcome>(record, "Outcome").unwrap();
        let credential = "internal/credential.openapi.json";
        round_trip::<CredentialRequest>(credential, "CredentialRequest").unwrap();
        round_trip::<ModelProvider>(credential, "ModelProvider").unwrap();
        round_trip::<Credential>(credential, "Credential").unwrap();
        round_trip::<ProjectKey>(credential, "ProjectKey").unwrap();
        round_trip::<Work>("internal/work.openapi.json", "Work").unwrap();
        round_trip::<RunResult>("internal/work.openapi.json", "RunResult").unwrap();
        round_trip::<AskedCall>("internal/work.openapi.json", "AskedCall").unwrap();
        round_trip::<CallDecision>("internal/work.openapi.json", "CallDecision").unwrap();
        let outbound = "internal/outbound.openapi.json";
        round_trip::<OidcProviderRequest>(outbound, "OidcProviderRequest").unwrap();
        round_trip::<OidcProvider>(outbound, "OidcProvider").unwrap();
        round_trip::<OidcTokenRequest>(outbound, "OidcTokenRequest").unwrap();
        round_trip::<OidcToken>(outbound, "OidcToken").unwrap();
        round_trip::<ModelCallRequest>(outbound, "ModelCallRequest").unwrap();
        round_trip::<ModelCall>(outbound, "ModelCall").unwrap();
        round_trip::<Message>(outbound, "Message").unwrap();
        round_trip::<Tool>(outbound, "Tool").unwrap();
        round_trip::<ToolResult>(outbound, "ToolResult").unwrap();
        round_trip::<ToolFailed>(outbound, "ToolFailed").unwrap();
        round_trip::<Returned>(outbound, "Returned").unwrap();
        round_trip::<ToolError>(outbound, "ToolError").unwrap();
        round_trip::<Reasoning>(outbound, "Reasoning").unwrap();
        round_trip::<ModelLine>(outbound, "ModelLine").unwrap();
        round_trip::<TextPiece>(outbound, "TextPiece").unwrap();
    }

    #[test]
    fn a_sha256_is_64_lowercase_hexadecimal_digits() {
        let digest = "9f2c1d0e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f10";
        assert!(is_sha256(digest));
        for refused in [
            &digest[1..],
            &format!("{digest}0"),
            &digest.to_uppercase(),
            &digest.replacen('9', "g", 1),
            &format!("../{}", &digest[3..]),
        ] {
            assert!(!is_sha256(refused), "{refused}");
        }
    }

    #[test]
    fn a_method_or_an_outcome_is_one_of_its_values() {
        let method = serde_json::to_value(Request::schema()).unwrap();
        assert_eq!(
            method["properties"]["method"]["enum"],
            serde_json::json!(["GET", "POST", "PUT", "PATCH", "DELETE"])
        );
        let outcome = serde_json::to_value(RunResult::schema()).unwrap();
        assert_eq!(
            outcome["properties"]["outcome"]["enum"],
            serde_json::json!(["succeeded", "failed", "waiting", "diverged"])
        );
        let decision = serde_json::to_value(CallDecision::schema()).unwrap();
        assert_eq!(
            decision["properties"]["reason"]["enum"],
            serde_json::json!(CALL_REFUSALS)
        );
    }
}
