//! A model call as `conductor` asks it, read and checked at the edge: every id, name and limit of
//! the outbound contract, and a conversation a model can answer. The model's id is checked here
//! again, after the project format, since it is written into no path but a provider's body, and
//! one carrying a path would be the first thing a changed wire sent somewhere else.

use std::collections::HashSet;

use protocol::{
    FINGERPRINT_MESSAGES_MAX, MODEL_CALL_TOOLS_MAX, Message, ModelCall, ModelCallRequest,
    OUTPUT_TOKENS_MAX, is_uuid,
};

/// The largest model call egress reads, as JSON, in bytes.
pub const MAX_MODEL_CALL_BYTES: usize = protocol::MODEL_CALL_MAX_BYTES;

/// The longest name of an agent, a provider or a tool.
const NAME_MAX_CHARS: usize = 64;
/// The longest model id.
const MODEL_MAX_CHARS: usize = 128;
/// The longest instructions, in bytes.
const INSTRUCTIONS_MAX_BYTES: usize = 32 * 1024;
/// The longest id of a tool the model chose.
const CHOICE_ID_MAX_CHARS: usize = 256;
/// The most digits of each number of a session step.
const STEP_DIGITS_MAX: usize = 9;

/// A request that is not one model call of the contract, or no conversation a model can answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Invalid {
    #[error("the body is not one model call of the contract's form")]
    Form,
    #[error("an id, a session step, a name, a model's id or a limit is outside the contract")]
    Value,
    #[error("the conversation is not one a model can answer")]
    Conversation,
}

/// The model call `body` holds, checked.
///
/// # Errors
///
/// [`Invalid::Form`] when it is not the contract's JSON, [`Invalid::Value`] when a value is
/// outside its limits, and [`Invalid::Conversation`] when the call is no conversation a model can
/// answer.
pub fn parse(body: &[u8]) -> Result<ModelCallRequest, Invalid> {
    let asked: ModelCallRequest = serde_json::from_slice(body).map_err(|_| Invalid::Form)?;
    let fits = is_uuid(&asked.project_id)
        && is_uuid(&asked.session_id)
        && is_step(&asked.session_step)
        && is_name(&asked.agent)
        && is_name(&asked.provider.name)
        && is_model(&asked.model)
        && within(&asked.call);
    if !fits {
        return Err(Invalid::Value);
    }
    if !answerable(&asked.call) {
        return Err(Invalid::Conversation);
    }
    Ok(asked)
}

/// Whether `text` is a name: a lowercase letter, then at most 63 lowercase letters, digits or `_`.
fn is_name(text: &str) -> bool {
    let mut characters = text.chars();
    characters
        .next()
        .is_some_and(|first| first.is_ascii_lowercase())
        && text.len() <= NAME_MAX_CHARS
        && characters.all(|character| {
            character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_'
        })
}

/// Whether `text` is a model's id: a letter or digit, then at most 127 of letters, digits, `.`,
/// `_`, `:` and `-`, so it holds no `/`, `?`, `#`, `%` or space.
fn is_model(text: &str) -> bool {
    let mut bytes = text.bytes();
    bytes
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric())
        && text.len() <= MODEL_MAX_CHARS
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
}

/// Whether `text` is a session step of a model call, `t<turn>/a<answer>/<attempt>`.
fn is_step(text: &str) -> bool {
    let number = |part: &str| {
        (1..=STEP_DIGITS_MAX).contains(&part.len())
            && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let parts: Vec<&str> = text.split('/').collect();
    match parts.as_slice() {
        [turn, answer, attempt] => {
            turn.strip_prefix('t').is_some_and(number)
                && answer.strip_prefix('a').is_some_and(number)
                && number(attempt)
        }
        _ => false,
    }
}

/// Whether the call's instructions, messages, tools and output are within their limits.
fn within(call: &ModelCall) -> bool {
    let tools_named = call.tools.iter().all(|tool| is_name(&tool.name));
    (1..=INSTRUCTIONS_MAX_BYTES).contains(&call.instructions.len())
        && (1..=FINGERPRINT_MESSAGES_MAX).contains(&call.messages.len())
        && call.tools.len() <= MODEL_CALL_TOOLS_MAX
        && tools_named
        && call.tools.iter().all(|tool| tool.input_schema.is_object())
        && (1..=OUTPUT_TOKENS_MAX).contains(&call.output)
}

/// Whether `call` is a conversation a model can answer: its tools named apart, its last message
/// the person's or the tools', each tool the model chose named and identified, and every result
/// answering a choice of the message right before it.
fn answerable(call: &ModelCall) -> bool {
    let mut names = HashSet::new();
    let tools_apart = call.tools.iter().all(|tool| names.insert(&tool.name));
    let ends_asking = matches!(
        call.messages.last(),
        Some(Message::User { .. } | Message::Results { .. })
    );
    let mut chosen: Vec<&str> = Vec::new();
    let results_answer = call.messages.iter().all(|message| match message {
        Message::Assistant { choices, .. } => {
            chosen = choices.iter().map(|choice| choice.id.as_str()).collect();
            choices.iter().all(|choice| {
                is_name(&choice.tool)
                    && (1..=CHOICE_ID_MAX_CHARS).contains(&choice.id.chars().count())
            })
        }
        Message::Results { results } => {
            let answered = !results.is_empty()
                && results
                    .iter()
                    .all(|result| chosen.contains(&result.choice()));
            chosen.clear();
            answered
        }
        Message::User { .. } => {
            chosen.clear();
            true
        }
    });
    tools_apart && ends_asking && results_answer
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn request(call: Value) -> Value {
        let mut request = json!({
            "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
            "session_id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
            "session_step": "t1/a1/1",
            "agent": "assistant",
            "provider": {"name": "main", "kind": "anthropic"},
            "model": "claude-sonnet-4-5",
            "request": "a.signed.request",
        });
        request["call"] = call;
        request
    }

    fn call(messages: Value, tools: Value) -> Value {
        let mut call = json!({"instructions": "Be brief.", "output": 1024});
        call["messages"] = messages;
        call["tools"] = tools;
        call
    }

    fn user() -> Value {
        json!({"role": "user", "text": "add a note hello"})
    }

    fn tool() -> Value {
        json!({"name": "add_note", "description": "Adds a note.", "input_schema": {"type": "object"}})
    }

    fn read(value: &Value) -> Result<ModelCallRequest, Invalid> {
        parse(value.to_string().as_bytes())
    }

    #[test]
    fn a_model_call_of_the_contract_is_read() {
        let asked = read(&request(call(json!([user()]), json!([tool()])))).unwrap();
        assert_eq!(asked.session_step, "t1/a1/1");
        assert_eq!(asked.call.tools[0].name, "add_note");
    }

    #[test]
    fn a_model_id_carrying_a_path_is_refused_before_anything_is_sent() {
        for model in [
            "../v1/files",
            "claude/../../admin",
            "a/b",
            "m?key=1",
            "m#x",
            "%2e%2e",
            "m m",
            ".hidden",
            "",
            &"m".repeat(129),
        ] {
            let mut asked = request(call(json!([user()]), json!([])));
            asked["model"] = model.into();
            assert_eq!(read(&asked).unwrap_err(), Invalid::Value, "{model}");
        }
        let mut longest = request(call(json!([user()]), json!([])));
        longest["model"] = "m".repeat(128).into();
        assert!(read(&longest).is_ok());
    }

    #[test]
    fn an_id_a_step_a_name_or_a_limit_outside_the_contract_is_refused() {
        let base = request(call(json!([user()]), json!([tool()])));
        let changes: [(&str, Value); 8] = [
            ("/project_id", json!("not-a-uuid")),
            ("/session_step", json!("t1/a1")),
            ("/session_step", json!("t1/a1/1234567890")),
            ("/agent", json!("Assistant")),
            ("/provider/name", json!("a-b")),
            ("/call/output", json!(65_537)),
            ("/call/instructions", json!("")),
            ("/call/tools/0/input_schema", json!("string")),
        ];
        for (pointer, value) in changes {
            let mut asked = base.clone();
            *asked.pointer_mut(pointer).unwrap() = value;
            assert_eq!(read(&asked).unwrap_err(), Invalid::Value, "{pointer}");
        }
        assert_eq!(parse(b"[]").unwrap_err(), Invalid::Form);
        let mut surprise = base;
        surprise["surprise"] = true.into();
        assert_eq!(read(&surprise).unwrap_err(), Invalid::Form);
    }

    #[test]
    fn what_is_no_answerable_conversation_is_refused() {
        let chose = json!({"role": "assistant", "text": "", "replay": null, "choices": [
            {"id": "c1", "tool": "add_note", "input": {}}
        ]});
        let answered = json!({"role": "results", "results": [{"choice": "c1", "output": 1}]});
        let stray = json!({"role": "results", "results": [{"choice": "c9", "output": 1}]});
        assert!(
            read(&request(call(
                json!([user(), chose, answered]),
                json!([tool()])
            )))
            .is_ok()
        );
        for refused in [
            call(json!([user(), chose]), json!([])),
            call(json!([user(), chose, stray]), json!([])),
            call(json!([user(), answered]), json!([])),
            call(json!([user()]), json!([tool(), tool()])),
        ] {
            assert_eq!(
                read(&request(refused.clone())).unwrap_err(),
                Invalid::Conversation,
                "{refused}"
            );
        }
        assert_eq!(
            read(&request(call(json!([]), json!([])))).unwrap_err(),
            Invalid::Value
        );
    }
}
