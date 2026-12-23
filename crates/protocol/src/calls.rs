//! The wire types of a run's calls: in the work contract, `sandbox` asks `conductor` before each
//! call of a run, naming its sequence, and gets the request to carry to `egress`, the answer saved
//! for it, that it waits, or why it may not leave; in the record contract, `egress` reports how a
//! connector call it sent ended.

use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::openapi::schema::{AdditionalProperties, Object, ObjectBuilder, OneOfBuilder, Type};
use utoipa::openapi::{RefOr, Schema};
use utoipa::{PartialSchema, ToSchema};

use super::models::variant;
use super::{Answer, SIGNED_REQUEST_EXAMPLE, SIGNED_REQUEST_MAX_CHARS, one_of, signed_request};

/// The longest endpoint a call names, `<connector>.<endpoint>`: two names of 64 characters.
pub const CALL_ENDPOINT_MAX_CHARS: usize = 129;
/// The longest body a call sends, in bytes of UTF-8, and so its request's facts, which are never
/// longer than its body; `AskedCall`, `Call` and `CallClaims` declare it as their `maxLength`, the
/// most characters so many bytes hold.
pub const CALL_BODY_MAX_BYTES: usize = 64 * 1024;
/// The largest call a unit reads, as JSON: its longest signed request beside its longest body, a
/// JSON string in which every byte may take two, as `"`, `\` and a line break do, and 1 KiB for
/// the rest.
pub const CALL_MAX_BYTES: usize = SIGNED_REQUEST_MAX_CHARS + 2 * CALL_BODY_MAX_BYTES + 1024;
/// Why `conductor` refuses a run's call: the run is not running; the tool does not use the
/// endpoint; no Grant that applies allows it; its connector has no live credential; it is not the
/// run's next call; the run made every call it may; it differs from the step saved at its sequence,
/// which stops a replayed run; or its step was sent and its answer is not known, so it is never
/// sent again.
pub const CALL_REFUSALS: [&str; 8] = [
    "not_running",
    "not_used",
    "no_grant",
    "credential_revoked",
    "out_of_sequence",
    "too_many_calls",
    "diverged",
    "uncertain",
];
const DECISIONS: [&str; 4] = ["send", "replay", "wait", "refused"];

fn decisions() -> Object {
    one_of(&DECISIONS)
}

fn refusals() -> Object {
    one_of(&CALL_REFUSALS)
}

/// A call a run's tool asks to make: its sequence within the run, the endpoint as
/// `<connector>.<endpoint>`, and the body it would send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"sequence": 1, "endpoint": "notes.create", "body": "{\"text\":\"hello\"}"})))]
pub struct AskedCall {
    #[schema(minimum = 1)]
    pub sequence: u32,
    #[schema(min_length = 1, max_length = 129)]
    pub endpoint: String,
    /// At most 65,536 bytes of UTF-8.
    #[schema(max_length = 65536)]
    pub body: String,
}

/// What `conductor` decided about an asked call: `send`, with the request to carry to `egress`;
/// `replay`, with the answer saved for the step at its sequence, which does not leave again;
/// `wait`, when the call writes and waits for its approval, so the run's attempt ends; or
/// `refused`, with why. `request`, `answer` and `reason` come only with their own decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"decision": "send", "request": SIGNED_REQUEST_EXAMPLE}),
    json!({"decision": "replay", "answer": {"status": 201, "body": "{\"id\":1,\"text\":\"hello\"}"}}),
    json!({"decision": "wait"}),
    json!({"decision": "refused", "reason": "diverged"})
))]
pub struct CallDecision {
    #[schema(schema_with = decisions)]
    pub decision: String,
    /// The request `conductor` signed for the call, which `sandbox` carries to `egress` as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(schema_with = signed_request)]
    pub request: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(schema_with = refusals)]
    pub reason: Option<String>,
}

impl CallDecision {
    fn decided(decision: &str) -> Self {
        Self {
            decision: decision.to_owned(),
            request: None,
            answer: None,
            reason: None,
        }
    }

    /// The call may leave with `request`, signed.
    #[must_use]
    pub fn send(request: String) -> Self {
        Self {
            request: Some(request),
            ..Self::decided("send")
        }
    }

    /// The call left in an earlier attempt and got `answer`, which it gets again without leaving.
    #[must_use]
    pub fn replay(answer: Answer) -> Self {
        Self {
            answer: Some(answer),
            ..Self::decided("replay")
        }
    }

    /// The call waits for its approval; the run's attempt ends here.
    #[must_use]
    pub fn wait() -> Self {
        Self::decided("wait")
    }

    /// The call may not leave, for `reason`, one of `CALL_REFUSALS`.
    #[must_use]
    pub fn refused(reason: &str) -> Self {
        Self {
            reason: Some(reason.to_owned()),
            ..Self::decided("refused")
        }
    }
}

/// How a connector call `egress` sent ended: the external system's answer, with the credential
/// struck from it, or uncertain, when none came within the time a call may take, so whether it
/// reached its host is not known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ConnectorCallOutcome {
    Answered(Answer),
    Uncertain {},
}

/// Its schema is written here because utoipa's derive does not refuse unknown fields beside an
/// externally tagged variant, and every internal schema refuses them.
impl PartialSchema for ConnectorCallOutcome {
    fn schema() -> RefOr<Schema> {
        let nothing = ObjectBuilder::new()
            .schema_type(Type::Object)
            .additional_properties(Some(AdditionalProperties::<Schema>::FreeForm(false)));
        let uncertain = ObjectBuilder::new()
            .schema_type(Type::Object)
            .property("uncertain", nothing)
            .required("uncertain")
            .additional_properties(Some(AdditionalProperties::<Schema>::FreeForm(false)));
        OneOfBuilder::new()
            .description(Some(
                "How a connector call ended: answered, with the credential struck from the answer, or uncertain, exactly one of them.",
            ))
            .item(variant("answered", &Answer::name()))
            .item(uncertain)
            .examples([
                json!({"answered": {"status": 201, "body": "{\"id\":1,\"text\":\"hello\"}"}}),
                json!({"uncertain": {}}),
            ])
            .into()
    }
}

impl ToSchema for ConnectorCallOutcome {
    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        schemas.push((Answer::name().into_owned(), Answer::schema()));
        <Answer as ToSchema>::schemas(schemas);
    }
}

#[cfg(test)]
mod tests {
    use crate::{Call, CallClaims, Declaration, RequestKeys, RequestPurpose, testing};

    use super::*;

    /// The largest call the call route lets out is within `CALL_MAX_BYTES` written as JSON: a body
    /// of `\`, two bytes each in the body and four in the call, beside its request signed with its
    /// facts as long, the longest path, of characters of four bytes, the most facts declared and the
    /// longest names.
    #[test]
    fn the_largest_call_written_as_json_is_within_its_limit() {
        let pairs = (CALL_BODY_MAX_BYTES - r#"{"t":""}"#.len()) / 2;
        let body = format!(r#"{{"t":"{}"}}"#, r"\\".repeat(pairs));
        assert_eq!(body.len(), CALL_BODY_MAX_BYTES);
        assert_eq!(crate::canonical(&body, None).as_deref(), Ok(body.as_str()));
        let name = |first: char| format!("{first}{}", "_".repeat(63));
        let call = CallClaims {
            run_id: "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22".to_owned(),
            step_id: "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b".to_owned(),
            sequence: u32::MAX,
            connector: name('c'),
            endpoint: name('e'),
            method: "DELETE".to_owned(),
            path: format!("/{}", "\u{10ffff}".repeat(1023)),
            declaration: Some(Declaration {
                body: (0..64).map(|index| format!("f{index:063}")).collect(),
            }),
            facts: body.clone(),
        };
        let keys = RequestKeys::read(&testing::key_line().unwrap()).unwrap();
        let request = keys
            .issue(
                "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
                RequestPurpose::Connector(call),
                i64::from(u32::MAX),
            )
            .unwrap();
        assert!(
            request.len() <= SIGNED_REQUEST_MAX_CHARS,
            "{} characters",
            request.len()
        );
        let written = serde_json::to_vec(&Call { request, body }).unwrap();
        assert!(written.len() <= CALL_MAX_BYTES, "{} bytes", written.len());
    }

    #[test]
    fn a_connector_calls_outcome_is_exactly_one_of_answered_or_uncertain() {
        let answered = json!({"answered": {"status": 201, "body": "{}"}});
        assert!(matches!(
            serde_json::from_value(answered.clone()).unwrap(),
            ConnectorCallOutcome::Answered(_)
        ));
        let mut both = answered;
        both["uncertain"] = json!({});
        for refused in [
            both,
            json!({}),
            json!({"uncertain": {"why": "slow"}}),
            json!("uncertain"),
            json!({"answered": {"status": 201}}),
        ] {
            assert!(
                serde_json::from_value::<ConnectorCallOutcome>(refused.clone()).is_err(),
                "{refused}"
            );
        }
    }
}
