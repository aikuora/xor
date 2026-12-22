//! The two dialects the provider speaks, as rig 0.47.2 reads them: which one a request is in and
//! which model it names, an answer written as that API streams it, one event per piece, its
//! failures, and the answer a request gets when nothing is scripted.

mod anthropic;
mod responses;

use serde_json::{Value, json};

use crate::script::{Answer, Choice, Fail};

/// The API a request is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    /// Anthropic's Messages API: the `anthropic` kind.
    Messages,
    /// `OpenAI`'s Responses API: the `openai` kind.
    Responses,
}

/// One event of a streamed answer, as written on the wire, and whether it carries a piece of
/// reasoning or of text, which `hold_after` counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame {
    /// The event, whole, with its blank line.
    pub text: String,
    /// Whether it carries a piece.
    pub piece: bool,
}

/// A tool the model chose, as both dialects write it.
#[derive(Debug, Clone, PartialEq)]
pub struct Chosen {
    pub id: String,
    pub name: String,
    pub input: Value,
}

/// The dialect a request to `path` is in, and the model its body names.
#[must_use]
pub fn route(path: &str, body: &Value) -> Option<(Dialect, String)> {
    let path = path.split('?').next().unwrap_or_default();
    let dialect = match path {
        "/v1/messages" => Dialect::Messages,
        _ if path.ends_with("/responses") => Dialect::Responses,
        _ => return None,
    };
    let model = body.get("model").and_then(Value::as_str)?;
    Some((dialect, model.to_owned()))
}

/// `answer`'s events in `dialect`, for `model`.
#[must_use]
pub fn frames(dialect: Dialect, model: &str, answer: &Answer) -> Vec<Frame> {
    let chosen: Vec<Chosen> = answer
        .choices
        .iter()
        .enumerate()
        .map(|(index, choice)| Chosen {
            id: format!("call_{index}"),
            name: choice.tool.clone(),
            input: choice.input.clone(),
        })
        .collect();
    match dialect {
        Dialect::Messages => anthropic::frames(model, answer, &chosen),
        Dialect::Responses => responses::frames(model, answer, &chosen),
    }
}

/// The status and the JSON body `dialect`'s provider answers `fail` with.
#[must_use]
pub fn failure(dialect: Dialect, fail: Fail) -> (u16, Value) {
    match dialect {
        Dialect::Messages => anthropic::failure(fail),
        Dialect::Responses => responses::failure(fail),
    }
}

/// The answer of a request with nothing scripted, from what it last says: `add a note <text>`
/// chooses `add_note` with that text, `list my notes` chooses `list_notes`, a tool's result is
/// answered with that result's text, and anything else with `ok`.
#[must_use]
pub fn unscripted(dialect: Dialect, request: &Value) -> Answer {
    let last = match dialect {
        Dialect::Messages => anthropic::last(request),
        Dialect::Responses => responses::last(request),
    };
    let choose = |tool: &str, input: Value| Answer {
        choices: vec![Choice {
            tool: tool.to_owned(),
            input,
        }],
        ..Answer::default()
    };
    let say = |text: String| Answer {
        text: vec![text],
        ..Answer::default()
    };
    match last {
        Some(Said::Asked(text)) => {
            let text = text.trim();
            if let Some(note) = text.strip_prefix("add a note ") {
                choose("add_note", json!({ "text": note }))
            } else if text == "list my notes" {
                choose("list_notes", json!({}))
            } else {
                say("ok".to_owned())
            }
        }
        Some(Said::Result(text)) => say(text),
        None => say("ok".to_owned()),
    }
}

/// What a request last says: the person's text, or a tool's result as text.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Said {
    Asked(String),
    Result(String),
}

/// The text of a part of a message, whichever way the dialect writes it: a string as it is, the
/// `text` of each part of a list, or any other JSON as written.
fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A server-sent event named `kind`, whose `data` carries it as its `type` too, as both dialects
/// write their events.
fn named(kind: &str, mut data: Value, piece: bool) -> Frame {
    data["type"] = json!(kind);
    Frame {
        text: format!("event: {kind}\ndata: {data}\n\n"),
        piece,
    }
}

/// `fields` as a JSON object, with only the members that have a value; `None` when none has.
fn present(fields: &[(&str, Option<u64>)]) -> Option<Value> {
    let object: serde_json::Map<String, Value> = fields
        .iter()
        .filter_map(|(name, value)| value.map(|value| ((*name).to_owned(), json!(value))))
        .collect();
    (!object.is_empty()).then_some(Value::Object(object))
}

/// What the tests of each dialect start from.
#[cfg(test)]
pub(crate) mod fixture {
    use serde_json::{Value, json};

    use super::{Chosen, Frame};
    use crate::script::{Answer, Usage};

    /// The JSON of `frame`'s `data:` line.
    pub fn data(frame: &Frame) -> Value {
        let line = (frame.text.lines())
            .find_map(|line| line.strip_prefix("data: "))
            .unwrap();
        serde_json::from_str(line).unwrap()
    }

    /// An answer of `reasoning` and `text` pieces that tells `usage`.
    pub fn answer(reasoning: &[&str], text: &[&str], usage: Usage) -> Answer {
        let owned = |pieces: &[&str]| pieces.iter().map(|&piece| piece.to_owned()).collect();
        Answer {
            reasoning: owned(reasoning),
            text: owned(text),
            usage,
            ..Answer::default()
        }
    }

    /// One tool chosen, `t`, with the input `{"q": 1}`.
    pub fn chosen() -> [Chosen; 1] {
        [Chosen {
            id: "call_0".into(),
            name: "t".into(),
            input: json!({"q": 1}),
        }]
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_path_names_its_dialect_and_the_body_its_model() {
        let body = json!({"model": "m"});
        assert_eq!(
            route("/v1/messages", &body),
            Some((Dialect::Messages, "m".into()))
        );
        assert_eq!(
            route("/v1/responses", &body),
            Some((Dialect::Responses, "m".into()))
        );
        assert_eq!(route("/v1/chat/completions", &body), None);
        assert_eq!(route("/v1/messages", &json!({})), None);
    }

    fn chose(answer: &Answer) -> Option<(&str, &Value)> {
        answer
            .choices
            .first()
            .map(|choice| (choice.tool.as_str(), &choice.input))
    }

    #[test]
    fn with_nothing_scripted_the_last_message_decides_the_answer() {
        let anthropic =
            |content: Value| json!({"messages": [{"role": "user", "content": content}]});
        let note = unscripted(Dialect::Messages, &anthropic(json!("add a note hello")));
        assert_eq!(chose(&note), Some(("add_note", &json!({"text": "hello"}))));
        let listed = unscripted(
            Dialect::Messages,
            &anthropic(json!([{"type": "text", "text": "list my notes"}])),
        );
        assert_eq!(chose(&listed), Some(("list_notes", &json!({}))));
        let result = anthropic(
            json!([{"type": "tool_result", "tool_use_id": "c", "content": "[{\"id\":1}]"}]),
        );
        assert_eq!(
            unscripted(Dialect::Messages, &result).text,
            ["[{\"id\":1}]"]
        );
        let responses = json!({"input": [
            {"role": "user", "content": [{"type": "input_text", "text": "add a note hi"}]}
        ]});
        let note = unscripted(Dialect::Responses, &responses);
        assert_eq!(chose(&note), Some(("add_note", &json!({"text": "hi"}))));
        let output =
            json!({"input": [{"type": "function_call_output", "call_id": "c", "output": "done"}]});
        assert_eq!(unscripted(Dialect::Responses, &output).text, ["done"]);
        assert_eq!(unscripted(Dialect::Responses, &json!({})).text, ["ok"]);
    }
}
