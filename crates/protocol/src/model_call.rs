//! The wire types of model calls in the outbound requests contract: the provider-neutral call
//! `conductor` asks `egress` to send, naming its session, session step, agent, provider and model,
//! and each line of the stream `egress` answers it with: pieces of text, tools chosen whole, then
//! the end or the failure.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::openapi::schema::{
    AdditionalProperties, ObjectBuilder, OneOfBuilder, Schema, SchemaType, Type,
};
use utoipa::openapi::{Ref, RefOr};
use utoipa::{PartialSchema, ToSchema};

use crate::models::{model_call_of, variant};
use crate::{Choice, ModelFailure, ModelProvider, Recorded, one_of};

/// The largest model call a request may carry, as JSON, in bytes.
pub const MODEL_CALL_MAX_BYTES: usize = 8 * 1024 * 1024;
/// The most tools a call offers, as many as an agent may.
pub const MODEL_CALL_TOOLS_MAX: usize = 64;
/// The most output tokens a call may ask for.
pub const OUTPUT_TOKENS_MAX: u32 = 65_536;

fn tool_example() -> Value {
    json!({
        "name": "add_note",
        "description": "Adds a note.",
        "input_schema": {"type": "object", "properties": {"text": {"type": "string"}}}
    })
}

fn messages_example() -> Value {
    json!([
        {"role": "user", "text": "add a note hello"},
        {
            "role": "assistant",
            "text": "",
            "choices": [{"id": "toolu_01", "tool": "add_note", "input": {"text": "hello"}}],
            "replay": null
        },
        {"role": "results", "results": [{"choice": "toolu_01", "output": {"id": 1}}]}
    ])
}

fn call_example() -> Value {
    json!({
        "instructions": "You keep the user's notes.",
        "messages": messages_example(),
        "tools": [tool_example()],
        "output": 8192,
        "reasoning": "low"
    })
}

/// How much the model reasons; absent, the model's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[schema(examples("low"))]
pub enum Reasoning {
    Low,
    Medium,
    High,
}

/// A tool the model may choose: its name, what it does, and its input's JSON Schema.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!(tool_example())))]
pub struct Tool {
    #[schema(pattern = "^[a-z][a-z0-9_]{0,63}$")]
    pub name: String,
    pub description: String,
    /// A JSON Schema object.
    pub input_schema: Value,
}

/// Why a chosen tool failed: its code and what the code says it with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"code": "no_grant", "parameters": {}})))]
pub struct ToolError {
    #[schema(min_length = 1, max_length = 256)]
    pub code: String,
    pub parameters: Value,
}

/// A chosen tool that returned, by the id of its choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"choice": "toolu_01", "output": {"id": 1}})))]
pub struct Returned {
    #[schema(min_length = 1, max_length = 256)]
    pub choice: String,
    pub output: Value,
}

/// A chosen tool that failed, by the id of its choice.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"choice": "toolu_01", "error": {"code": "no_grant", "parameters": {}}})))]
pub struct ToolFailed {
    #[schema(min_length = 1, max_length = 256)]
    pub choice: String,
    pub error: ToolError,
}

/// What a chosen tool gave: it returned or it failed, exactly one of them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(untagged)]
#[schema(examples(
    json!({"choice": "toolu_01", "output": {"id": 1}}),
    json!({"choice": "toolu_01", "error": {"code": "no_grant", "parameters": {}}})
))]
pub enum ToolResult {
    Returned(Returned),
    Failed(ToolFailed),
}

impl ToolResult {
    /// The id of the choice it answers.
    #[must_use]
    pub fn choice(&self) -> &str {
        match self {
            Self::Returned(returned) => &returned.choice,
            Self::Failed(failed) => &failed.choice,
        }
    }
}

/// One message of the conversation, by its `role`: what the person wrote, what the model answered
/// before with what its provider needs back of it, or what the tools it chose gave.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case", deny_unknown_fields)]
pub enum Message {
    User {
        text: String,
    },
    Assistant {
        text: String,
        choices: Vec<Choice>,
        replay: Value,
    },
    Results {
        results: Vec<ToolResult>,
    },
}

/// One kind of message: an object of `role` and the other properties, refusing any other.
fn role(name: &str) -> ObjectBuilder {
    ObjectBuilder::new()
        .schema_type(Type::Object)
        .property("role", one_of(&[name]))
        .required("role")
        .additional_properties(Some(AdditionalProperties::<Schema>::FreeForm(false)))
}

fn text() -> ObjectBuilder {
    ObjectBuilder::new().schema_type(Type::String)
}

/// Its schema is written here because utoipa's derive cannot refuse unknown fields in each kind
/// of a tagged enum, and every internal schema refuses them.
impl PartialSchema for Message {
    fn schema() -> RefOr<Schema> {
        let user = role("user").property("text", text()).required("text");
        let choices = utoipa::openapi::schema::ArrayBuilder::new()
            .items(Ref::from_schema_name(Choice::name()));
        let assistant = role("assistant")
            .property("text", text())
            .required("text")
            .property("choices", choices)
            .required("choices")
            .property(
                "replay",
                ObjectBuilder::new()
                    .schema_type(SchemaType::AnyValue)
                    .description(Some(
                        "What its provider needs back, as egress gave it; `null` for nothing.",
                    )),
            )
            .required("replay");
        let results = utoipa::openapi::schema::ArrayBuilder::new()
            .items(Ref::from_schema_name(ToolResult::name()))
            .min_items(Some(1));
        let results = role("results")
            .property("results", results)
            .required("results");
        let examples = messages_example().as_array().cloned().unwrap_or_default();
        OneOfBuilder::new()
            .description(Some(
                "One message of the conversation, by its `role`: what the person wrote, what the model answered before with what its provider needs back of it, or what the tools it chose gave.",
            ))
            .item(user)
            .item(assistant)
            .item(results)
            .examples(examples)
            .into()
    }
}

impl ToSchema for Message {
    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        schemas.push((Choice::name().into_owned(), Choice::schema()));
        schemas.push((ToolResult::name().into_owned(), ToolResult::schema()));
        <ToolResult as ToSchema>::schemas(schemas);
    }
}

/// A call to a model, naming no provider: the agent's instructions, the conversation, oldest
/// first, whose last message the model answers, the tools it may choose, the most tokens it may
/// write, and how much it reasons.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!(call_example())))]
pub struct ModelCall {
    #[schema(min_length = 1, max_length = 32768)]
    pub instructions: String,
    #[schema(min_items = 1, max_items = 1024)]
    pub messages: Vec<Message>,
    #[schema(max_items = 64)]
    pub tools: Vec<Tool>,
    #[schema(minimum = 1, maximum = 65536)]
    pub output: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<Reasoning>,
}

model_call_of! {
    /// A model call to send: the session and its session step it answers, the agent, the provider
    /// by its declared name and kind, the model's id at that provider, and the call.
    #[schema(examples(json!({
        "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
        "session_id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
        "session_step": "t2/a1/1",
        "agent": "assistant",
        "provider": {"name": "main", "kind": "openai"},
        "model": "gpt-5",
        "call": call_example()
    })))]
    ModelCallRequest {
        call: ModelCall,
    }
}

/// A piece of the answer's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"text": "I added "})))]
pub struct TextPiece {
    pub text: String,
}

/// One line of a model call's answer, exactly one of: a piece of its text, a tool the model chose,
/// whole, and last the end, naming the model call's record entry, or the failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ModelLine {
    Text(TextPiece),
    Choice(Choice),
    End(Recorded),
    Failed(ModelFailure),
}

/// Its schema is written here because utoipa's derive does not refuse unknown fields beside an
/// externally tagged variant, and every internal schema refuses them.
impl PartialSchema for ModelLine {
    fn schema() -> RefOr<Schema> {
        OneOfBuilder::new()
            .description(Some(
                "One line of a model call's answer, exactly one of: a piece of its text, a tool the model chose, whole, and last the end, naming the model call's record entry, or the failure.",
            ))
            .item(variant("text", &TextPiece::name()))
            .item(variant("choice", &Choice::name()))
            .item(variant("end", &Recorded::name()))
            .item(variant("failed", &ModelFailure::name()))
            .examples([
                json!({"text": {"text": "I added "}}),
                json!({"choice": {"id": "toolu_01", "tool": "add_note", "input": {"text": "hello"}}}),
                json!({"end": {"entry_id": 42}}),
                json!({"failed": {"code": "rate_limited", "retry_after": 2}}),
            ])
            .into()
    }
}

impl ToSchema for ModelLine {
    fn schemas(schemas: &mut Vec<(String, RefOr<Schema>)>) {
        schemas.push((TextPiece::name().into_owned(), TextPiece::schema()));
        schemas.push((Choice::name().into_owned(), Choice::schema()));
        schemas.push((Recorded::name().into_owned(), Recorded::schema()));
        schemas.push((ModelFailure::name().into_owned(), ModelFailure::schema()));
        <ModelFailure as ToSchema>::schemas(schemas);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_exactly_one_of_its_kinds() {
        let end: ModelLine = serde_json::from_value(json!({"end": {"entry_id": 7}})).unwrap();
        assert_eq!(end, ModelLine::End(Recorded { entry_id: 7 }));
        for refused in [
            json!({}),
            json!({"text": {"text": "a"}, "end": {"entry_id": 7}}),
            json!({"reasoning": {"text": "a"}}),
            json!({"text": {"text": "a", "surprise": 1}}),
        ] {
            assert!(
                serde_json::from_value::<ModelLine>(refused.clone()).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_message_is_one_of_its_roles_and_a_result_one_of_its_forms() {
        let messages: Vec<Message> = serde_json::from_value(messages_example()).unwrap();
        assert_eq!(serde_json::to_value(&messages).unwrap(), messages_example());
        for refused in [
            json!({"role": "system", "text": "a"}),
            json!({"role": "user", "text": "a", "surprise": 1}),
            json!({"role": "results", "results": [{"choice": "c", "output": 1, "error": {"code": "x", "parameters": {}}}]}),
            json!({"role": "results", "results": [{"choice": "c", "output": 1, "surprise": 1}]}),
        ] {
            assert!(
                serde_json::from_value::<Message>(refused.clone()).is_err(),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_call_without_reasoning_asks_the_model_s_own() {
        let mut call = call_example();
        call.as_object_mut().unwrap().remove("reasoning");
        let read: ModelCall = serde_json::from_value(call.clone()).unwrap();
        assert_eq!(read.reasoning, None);
        assert_eq!(serde_json::to_value(read).unwrap(), call);
    }
}
