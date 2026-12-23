//! The wire types of model calls in the record-before-sending contract: the model call `egress`
//! records before it leaves, naming its session, session step, agent, provider and model with the
//! fingerprint of what it asks, and its outcome, once: the answer with the usage the provider
//! reported, or the failure.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::openapi::schema::{AdditionalProperties, ObjectBuilder, OneOfBuilder, Schema, Type};
use utoipa::openapi::{Ref, RefOr};
use utoipa::{PartialSchema, ToSchema};

use crate::{ConnectorCallOutcome, ModelProvider};

/// The largest outcome of a model call a request may carry, as JSON, in bytes.
pub const OUTCOME_MAX_BYTES: usize = 2 * 1024 * 1024;
/// The most messages a fingerprint hashes.
pub const FINGERPRINT_MESSAGES_MAX: usize = 1024;

/// A part's hash in every example.
const HASH_EXAMPLE: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

/// A model call about to leave, as the record reads it.
fn record_example() -> Value {
    model_call_example("fingerprint", fingerprint_example())
}

fn fingerprint_example() -> Value {
    json!({"tools": HASH_EXAMPLE, "instructions": HASH_EXAMPLE, "messages": [HASH_EXAMPLE]})
}

fn usage_example() -> Value {
    json!({
        "input_tokens": 1050,
        "output_tokens": 300,
        "cached_input_tokens": 900,
        "cache_creation_input_tokens": 50
    })
}

fn answer_example() -> Value {
    json!({
        "text": "I added the note.",
        "choices": [{"id": "toolu_01", "tool": "add_note", "input": {"text": "hello"}}],
        "replay": {"blocks": []},
        "finish": "tool_calls",
        "usage": usage_example()
    })
}

fn failure_example() -> Value {
    json!({"code": "rate_limited", "retry_after": 2})
}

/// What a model call asks, with none of its content: the SHA-256, in lowercase hexadecimal, of the
/// JSON of each part alone, the tools offered as one part, the instructions, and each message in
/// order, so two calls show at once which part changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!(fingerprint_example())))]
pub struct Fingerprint {
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub tools: String,
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub instructions: String,
    /// Each message's hash, oldest first.
    #[schema(max_items = 1024)]
    pub messages: Vec<String>,
}

/// Declares a model call's wire type: the fields every model call names (its project, the session
/// and session step it answers, the agent, the provider by its declared name and kind, the model's
/// id at that provider, and the request `conductor` signed for it), then the one field of its own,
/// each read only as its schema says.
macro_rules! model_call_of {
    ($(#[$meta:meta])* $name:ident { $(#[$own_meta:meta])* $own:ident: $own_type:ty $(,)? }) => {
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
        #[serde(deny_unknown_fields)]
        $(#[$meta])*
        pub struct $name {
            #[schema(format = "uuid")]
            pub project_id: String,
            #[schema(format = "uuid")]
            pub session_id: String,
            /// The session step of a model call: `t<turn>/a<answer>/<attempt>`.
            #[schema(pattern = "^t[0-9]{1,9}/a[0-9]{1,9}/[0-9]{1,9}$")]
            pub session_step: String,
            #[schema(pattern = "^[a-z][a-z0-9_]{0,63}$")]
            pub agent: String,
            pub provider: ModelProvider,
            #[schema(pattern = "^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$")]
            pub model: String,
            /// The request `conductor` signed for this model call, whose claims name its project,
            /// session, session step, provider and model.
            #[schema(schema_with = crate::signed_request)]
            pub request: String,
            $(#[$own_meta])*
            pub $own: $own_type,
        }

        impl $name {
            /// Whether `claims` name this model call: its project, session, session step,
            /// provider and model.
            #[must_use]
            pub fn is_named_by(&self, claims: &$crate::RequestClaims) -> bool {
                claims.project_id == self.project_id
                    && claims.model().is_some_and(|model| {
                        model.session_id == self.session_id
                            && model.session_step == self.session_step
                            && model.provider == self.provider
                            && model.model == self.model
                    })
            }
        }
    };
}
pub(crate) use model_call_of;

/// The example of a model call's wire type: the fields every model call names, the session's
/// first model step, beside `own`, the field of its own, and its value.
pub(crate) fn model_call_example(own: &str, value: Value) -> Value {
    let mut example = json!({
        "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
        "session_id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
        "session_step": "t1/a1/1",
        "agent": "assistant",
        "provider": {"name": "anthropic", "kind": "anthropic"},
        "model": "claude-sonnet-4-5",
        "request": crate::requests::MODEL_REQUEST_EXAMPLE
    });
    example[own] = value;
    example
}

model_call_of! {
    /// A model call about to leave: the session and its session step it answers, the agent, the
    /// provider by its declared name and kind, the model's id at that provider, and what it asks.
    #[schema(examples(record_example))]
    ModelCallRecord {
        fingerprint: Fingerprint,
    }
}

/// A tool the model chose, whole: its id as the provider gave it, the tool, and its input as the
/// model wrote it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"id": "toolu_01", "tool": "add_note", "input": {"text": "hello"}})))]
pub struct Choice {
    #[schema(min_length = 1, max_length = 256)]
    pub id: String,
    #[schema(pattern = "^[a-z][a-z0-9_]{0,63}$")]
    pub tool: String,
    pub input: Value,
}

/// Why an answer ended: the model finished it, stopped to call tools, was cut at its output
/// limit, or the provider gave another reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(examples("stop"))]
pub enum Finish {
    Stop,
    ToolCalls,
    OutputLimit,
    Other,
}

impl Finish {
    /// The reason as the contract writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stop => "stop",
            Self::ToolCalls => "tool_calls",
            Self::OutputLimit => "output_limit",
            Self::Other => "other",
        }
    }
}

/// The tokens a call consumed, as rig reports them: input counts every token the model read,
/// cache reads and writes included, output every token it wrote, reasoning included. A count the
/// provider did not report is absent, never a zero standing for one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!(usage_example())))]
pub struct Usage {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<u32>,
    /// The part of the input read from the provider's cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached_input_tokens: Option<u32>,
    /// The part of the input written to the provider's cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_creation_input_tokens: Option<u32>,
    /// The part of the output the model spent reasoning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<u32>,
}

/// A model's answer: its text, the tools it chose, what its provider needs back of it, why it
/// ended, and what it consumed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!(answer_example())))]
pub struct ModelAnswer {
    pub text: String,
    pub choices: Vec<Choice>,
    /// Opaque to `conductor`; `null` when the provider needs nothing back.
    pub replay: Value,
    pub finish: Finish,
    pub usage: Usage,
}

/// Why a model call failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(examples("provider_unavailable"))]
pub enum FailureCode {
    KeyRefused,
    ModelNotFound,
    NotPermitted,
    ReasoningRefused,
    NoBalance,
    InputTooLong,
    ProviderRefused,
    ProviderUnavailable,
    AnswerTooLarge,
    AnswerTooSlow,
    RateLimited,
}

impl FailureCode {
    pub const ALL: [Self; 11] = [
        Self::KeyRefused,
        Self::ModelNotFound,
        Self::NotPermitted,
        Self::ReasoningRefused,
        Self::NoBalance,
        Self::InputTooLong,
        Self::ProviderRefused,
        Self::ProviderUnavailable,
        Self::AnswerTooLarge,
        Self::AnswerTooSlow,
        Self::RateLimited,
    ];

    /// The code as the contract writes it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        FAILURE_NAMES
            .iter()
            .find(|(code, _)| *code == self)
            .map_or("", |(_, name)| name)
    }
}

/// Each failure code, with the name the contract writes it as.
const FAILURE_NAMES: [(FailureCode, &str); 11] = [
    (FailureCode::KeyRefused, "key_refused"),
    (FailureCode::ModelNotFound, "model_not_found"),
    (FailureCode::NotPermitted, "not_permitted"),
    (FailureCode::ReasoningRefused, "reasoning_refused"),
    (FailureCode::NoBalance, "no_balance"),
    (FailureCode::InputTooLong, "input_too_long"),
    (FailureCode::ProviderRefused, "provider_refused"),
    (FailureCode::ProviderUnavailable, "provider_unavailable"),
    (FailureCode::AnswerTooLarge, "answer_too_large"),
    (FailureCode::AnswerTooSlow, "answer_too_slow"),
    (FailureCode::RateLimited, "rate_limited"),
];

/// A failed model call: its code, and, when the provider said so, how many seconds to wait
/// before asking again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!(failure_example())))]
pub struct ModelFailure {
    pub code: FailureCode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<u32>,
}

/// How a model call ended: answered or failed, exactly one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ModelCallOutcome {
    Answered(ModelAnswer),
    Failed(ModelFailure),
}

/// One way a value is told, among others: an object of `name` alone, whose value is the schema
/// `of`.
pub(crate) fn variant(name: &str, of: &str) -> ObjectBuilder {
    ObjectBuilder::new()
        .schema_type(Type::Object)
        .property(name, Ref::from_schema_name(of))
        .required(name)
        .additional_properties(Some(AdditionalProperties::<Schema>::FreeForm(false)))
}

/// Its schema is written here because utoipa's derive does not refuse unknown fields beside an
/// externally tagged variant, and every internal schema refuses them.
impl PartialSchema for ModelCallOutcome {
    fn schema() -> RefOr<Schema> {
        OneOfBuilder::new()
            .description(Some(
                "How a model call ended: answered or failed, exactly one of them.",
            ))
            .item(variant("answered", &ModelAnswer::name()))
            .item(variant("failed", &ModelFailure::name()))
            .examples([
                json!({"answered": answer_example()}),
                json!({"failed": failure_example()}),
            ])
            .into()
    }
}

impl ToSchema for ModelCallOutcome {
    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        schemas.push((ModelAnswer::name().into_owned(), ModelAnswer::schema()));
        <ModelAnswer as ToSchema>::schemas(schemas);
        schemas.push((ModelFailure::name().into_owned(), ModelFailure::schema()));
        <ModelFailure as ToSchema>::schemas(schemas);
    }
}

/// The outcome of a recorded call, for its project: a model call's or a connector call's, exactly
/// one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "model_call": {"answered": answer_example()}}),
    json!({"project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "model_call": {"failed": failure_example()}}),
    json!({"project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "connector_call": {"answered": {"status": 201, "body": "{\"id\":1,\"text\":\"hello\"}"}}}),
    json!({"project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", "connector_call": {"uncertain": {}}})
))]
pub struct Outcome {
    #[schema(format = "uuid")]
    pub project_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_call: Option<ModelCallOutcome>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector_call: Option<ConnectorCallOutcome>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outcome_is_exactly_one_of_answered_or_failed() {
        let answered = json!({"answered": answer_example()});
        assert!(matches!(
            serde_json::from_value(answered.clone()).unwrap(),
            ModelCallOutcome::Answered(_)
        ));
        let mut both = answered;
        both["failed"] = failure_example();
        for refused in [
            both,
            json!({}),
            json!({"failed": {"code": "melted"}}),
            json!({"failed": {"code": "rate_limited", "retry_after": -1}}),
            json!({"answered": {"text": "", "choices": [], "replay": null, "finish": "stop", "usage": {"input_tokens": 1, "cost": 3}}}),
        ] {
            assert!(
                serde_json::from_value::<ModelCallOutcome>(refused.clone()).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_count_the_provider_did_not_report_stays_absent() {
        let usage: Usage = serde_json::from_value(json!({"input_tokens": 1000})).unwrap();
        assert_eq!(usage.cache_creation_input_tokens, None);
        assert_eq!(
            serde_json::to_value(usage).unwrap(),
            json!({"input_tokens": 1000})
        );
    }

    #[test]
    fn every_code_and_finish_is_written_as_the_contract_writes_it() {
        for code in FailureCode::ALL {
            assert_eq!(serde_json::to_value(code).unwrap(), json!(code.as_str()));
        }
        for finish in [
            Finish::Stop,
            Finish::ToolCalls,
            Finish::OutputLimit,
            Finish::Other,
        ] {
            assert_eq!(
                serde_json::to_value(finish).unwrap(),
                json!(finish.as_str())
            );
        }
    }
}
