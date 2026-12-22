//! A model call as rig asks a model: its instructions, its conversation, the tools it may choose,
//! the most it may write, how much it reasons, and the provider's short cache, asked so that a
//! provider or model that does not take an option ignores it rather than failing the call.

use protocol::{Choice, Message, ModelCall, Reasoning, ToolResult};
use rig_core::completion::{
    CacheRetention, CompletionRequest, Effort, GenerationOptions, Message as RigMessage,
    OnUnsupported, Reasoning as RigReasoning, ToolDefinition,
};
use rig_core::message::{CallId, ToolCall, ToolName, ToolResult as RigResult, ToolResultContent};
use serde_json::{Value, json};

use super::rig_replay::turn;

/// `call` as rig asks a model, every result tied to its choice and its tool; `None` when a name is
/// empty, which the call's checks already refused.
pub fn request(call: &ModelCall) -> Option<CompletionRequest> {
    // The tool of each choice of the message before, which its results name.
    let mut chose: Vec<(&str, &str)> = Vec::new();
    let mut messages = Vec::with_capacity(call.messages.len());
    for said in &call.messages {
        messages.push(match said {
            Message::User { text } => RigMessage::user(text.clone()),
            Message::Assistant {
                text,
                choices,
                replay,
            } => {
                chose = choices
                    .iter()
                    .map(|choice| (choice.id.as_str(), choice.tool.as_str()))
                    .collect();
                RigMessage::Assistant(turn(text, choices, replay)?)
            }
            Message::Results { results } => {
                let results: Option<Vec<RigResult>> = results
                    .iter()
                    .map(|result| answered(result, &chose))
                    .collect();
                RigMessage::tool_results(results?)
            }
        });
    }
    let asked = messages.pop()?;
    let tools: Option<Vec<ToolDefinition>> = call
        .tools
        .iter()
        .map(|tool| {
            let name = ToolName::new(tool.name.as_str()).ok()?;
            Some(ToolDefinition::new(
                name,
                tool.description.clone(),
                tool.input_schema.clone(),
            ))
        })
        .collect();
    Some(
        CompletionRequest::new(asked)
            .preamble(call.instructions.clone())
            .messages(messages)
            .tools(tools?)
            .max_tokens(u64::from(call.output))
            .options(options(call.reasoning)),
    )
}

/// The portable options of a call: the provider's short cache, and the reasoning `asked` names, the
/// model's own when none.
///
/// Decision: a cache is an optimization and rig translates each effort to what each provider and
/// model takes, so an option a provider or model does not take is ignored, never a failure; a
/// provider that refuses the reasoning itself still fails the call as `reasoning_refused`.
fn options(asked: Option<Reasoning>) -> GenerationOptions {
    let options = GenerationOptions::new()
        .cache(CacheRetention::Short)
        .on_unsupported(OnUnsupported::Ignore);
    let effort = match asked {
        None => return options,
        Some(Reasoning::Low) => Effort::Low,
        Some(Reasoning::Medium) => Effort::Medium,
        Some(Reasoning::High) => Effort::High,
    };
    options.reasoning(RigReasoning::Effort(effort))
}

/// `result` as rig gives it back to the model, named by the tool its choice had in `chose`.
fn answered(result: &ToolResult, chose: &[(&str, &str)]) -> Option<RigResult> {
    let (_, tool) = chose.iter().find(|(id, _)| *id == result.choice())?;
    let (content, is_error) = match result {
        ToolResult::Returned(returned) => (returned.output.clone(), false),
        ToolResult::Failed(failed) => (
            json!({"code": failed.error.code, "parameters": failed.error.parameters}),
            true,
        ),
    };
    Some(RigResult {
        call: CallId::from_wire(result.choice().to_owned()),
        name: ToolName::new(*tool).ok()?,
        content: vec![ToolResultContent::json(content)],
        is_error,
    })
}

/// What the model chose with `call`: its input as the object it wrote, or, when what it wrote was
/// no JSON object, that text.
pub fn chosen(call: &ToolCall) -> Choice {
    let input = match &call.function.invalid_arguments {
        Some(written) => Value::String(written.clone()),
        None => call.function.arguments_value(),
    };
    Choice {
        id: call.id.wire().into_owned(),
        tool: call.function.name.as_str().to_owned(),
        input,
    }
}

#[cfg(test)]
mod tests {
    use rig_core::message::ToolFunction;

    use super::*;

    fn call(value: Value) -> ModelCall {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn a_call_goes_with_its_instructions_tools_output_cache_and_reasoning() {
        let asked = request(&call(json!({
            "instructions": "Be brief.",
            "tools": [{"name": "add_note", "description": "Adds a note.", "input_schema": {"type": "object"}}],
            "messages": [
                {"role": "user", "text": "add a note hello"},
                {"role": "assistant", "text": "", "replay": null, "choices": [{"id": "c1", "tool": "add_note", "input": {"text": "hello"}}]},
                {"role": "results", "results": [{"choice": "c1", "output": {"id": 1}}]},
            ],
            "output": 2048,
            "reasoning": "high"
        })))
        .unwrap();
        let tools: Vec<&str> = asked.tools.iter().map(|tool| tool.name.as_str()).collect();
        assert_eq!(tools, ["add_note"]);
        assert_eq!(asked.max_tokens, Some(2048));
        assert_eq!(asked.options.cache, Some(CacheRetention::Short));
        assert_eq!(
            asked.options.reasoning,
            Some(RigReasoning::Effort(Effort::High))
        );
        assert_eq!(asked.options.unsupported_policy(), OnUnsupported::Ignore);
        assert_eq!(asked.system_instructions(), Some("Be brief."));
    }

    #[test]
    fn a_choice_carries_its_input_as_the_model_wrote_it() {
        let name = ToolName::new("add_note").unwrap();
        let made = |arguments: &str| {
            ToolCall::from_wire("call_1", ToolFunction::parse(name.clone(), arguments))
        };
        assert_eq!(
            chosen(&made(r#"{"text": "a"}"#)).input,
            json!({"text": "a"})
        );
        assert_eq!(chosen(&made(r#"{"text": "a"}"#)).id, "call_1");
        assert_eq!(chosen(&made("nothing")).input, json!("nothing"));
    }
}
