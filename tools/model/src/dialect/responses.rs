//! `OpenAI`'s Responses API, streamed: what rig 0.47.2's Responses decoder reads
//! (`providers/openai/responses_api/streaming.rs`), for `openai`, which rig sends to
//! `POST <base>/responses`. Each event is named and carries its `type`.

use serde_json::{Value, json};

use super::{Chosen, Frame, Said, named, present, text_of};
use crate::script::{Answer, Fail};

/// `answer` as Responses events: a reasoning item whose summary streams one delta per piece, a
/// message item whose text streams one delta per piece, a function call item per choice, each
/// announced and done, then `response.completed` with every item and the usage, or
/// `response.incomplete` when the answer stops at its output limit.
pub fn frames(model: &str, answer: &Answer, chosen: &[Chosen]) -> Vec<Frame> {
    let mut frames = vec![named(
        "response.created",
        json!({"response": {"id": "resp_model", "status": "in_progress", "model": model, "output": []}}),
        false,
    )];
    let mut output = Vec::new();
    if !answer.reasoning.is_empty() {
        let id = format!("rs_{}", output.len());
        let item = json!({"type": "reasoning", "id": id, "summary": []});
        let text = answer.reasoning.concat();
        let done = json!({
            "type": "reasoning", "id": id,
            "summary": [{"type": "summary_text", "text": text}],
        });
        let kind = "response.reasoning_summary_text.delta";
        let deltas = pieces(kind, "summary_index", &answer.reasoning);
        streamed(&mut frames, &mut output, (item, done), deltas);
    }
    if !answer.text.is_empty() {
        let id = format!("msg_{}", output.len());
        let item = json!({
            "type": "message", "id": id, "role": "assistant", "status": "in_progress",
            "content": [],
        });
        let text = answer.text.concat();
        let done = json!({
            "type": "message", "id": id, "role": "assistant", "status": "completed",
            "content": [{"type": "output_text", "text": text, "annotations": []}],
        });
        let deltas = pieces("response.output_text.delta", "content_index", &answer.text);
        streamed(&mut frames, &mut output, (item, done), deltas);
    }
    for choice in chosen {
        let id = format!("fc_{}", output.len());
        let arguments = choice.input.to_string();
        let item = json!({
            "type": "function_call", "id": id, "call_id": choice.id, "name": choice.name,
            "arguments": "", "status": "in_progress",
        });
        let mut done = item.clone();
        done["arguments"] = json!(arguments);
        done["status"] = json!("completed");
        let delta = (
            "response.function_call_arguments.delta",
            json!({ "delta": arguments }),
            false,
        );
        streamed(&mut frames, &mut output, (item, done), vec![delta]);
    }
    frames.push(completed(model, answer, &output));
    frames
}

/// One delta event named `kind` per piece of `pieces`, of the item's first part, `index` naming
/// which.
fn pieces<'a>(kind: &'a str, index: &str, pieces: &[String]) -> Vec<(&'a str, Value, bool)> {
    (pieces.iter())
        .map(|piece| (kind, json!({ index: 0, "delta": piece }), true))
        .collect()
}

/// One output item, announced as `item`, its `deltas` (each its event's name, its fields and
/// whether it carries a piece) addressed to it, and done as `done`, which joins `output`.
fn streamed(
    frames: &mut Vec<Frame>,
    output: &mut Vec<Value>,
    (item, done): (Value, Value),
    deltas: Vec<(&str, Value, bool)>,
) {
    let at = output.len();
    frames.push(named(
        "response.output_item.added",
        json!({"output_index": at, "item": item}),
        false,
    ));
    for (kind, mut delta, piece) in deltas {
        delta["output_index"] = json!(at);
        delta["item_id"] = item["id"].clone();
        frames.push(named(kind, delta, piece));
    }
    frames.push(named(
        "response.output_item.done",
        json!({"output_index": at, "item": done}),
        false,
    ));
    output.push(done);
}

/// `response.completed`, with every item of `output` and the usage; `response.incomplete` for its
/// output limit when the answer stops there.
fn completed(model: &str, answer: &Answer, output: &[Value]) -> Frame {
    let mut response = json!({
        "id": "resp_model", "status": "completed", "model": model, "output": output,
    });
    if let Some(usage) = usage(answer) {
        response["usage"] = usage;
    }
    let kind = if answer.max_tokens {
        response["status"] = json!("incomplete");
        response["incomplete_details"] = json!({"reason": "max_output_tokens"});
        "response.incomplete"
    } else {
        "response.completed"
    };
    named(kind, json!({ "response": response }), false)
}

/// What the request last says: its last input item's tool output, or else its text.
pub fn last(request: &Value) -> Option<Said> {
    let item = match request.get("input")? {
        Value::String(text) => return Some(Said::Asked(text.clone())),
        input => input.as_array()?.last()?,
    };
    Some(if item["type"] == "function_call_output" {
        Said::Result(text_of(&item["output"]))
    } else {
        Said::Asked(text_of(&item["content"]))
    })
}

/// `OpenAI`'s error: `{"error": {"message", "type", "param", "code"}}`, an input too long told by
/// its code, `context_length_exceeded`.
pub fn failure(fail: Fail) -> (u16, Value) {
    let (status, kind, code, message) = match fail {
        Fail::InputTooLong => (
            400,
            "invalid_request_error",
            json!("context_length_exceeded"),
            "This model's maximum context length was exceeded by the messages.",
        ),
        Fail::Status(401) => (
            401,
            "invalid_request_error",
            json!("invalid_api_key"),
            "Incorrect API key provided.",
        ),
        Fail::Status(429) => (
            429,
            "requests",
            json!("rate_limit_exceeded"),
            "Rate limit reached for requests.",
        ),
        Fail::Status(status) if status >= 500 => (
            status,
            "server_error",
            Value::Null,
            "The server had an error while processing your request.",
        ),
        Fail::Status(status) => (
            status,
            "invalid_request_error",
            Value::Null,
            "The request was refused.",
        ),
    };
    let body = json!({"error": {"message": message, "type": kind, "param": null, "code": code}});
    (status, body)
}

/// The usage rig reads back as scripted: `input_tokens`, `output_tokens`, and the cache's and the
/// reasoning's counters in their details.
fn usage(answer: &Answer) -> Option<Value> {
    let usage = &answer.usage;
    let mut fields = present(&[
        ("input_tokens", usage.input_tokens),
        ("output_tokens", usage.output_tokens),
    ])
    .unwrap_or_else(|| json!({}));
    if let Some(input) = present(&[
        ("cached_tokens", usage.cache_read_tokens),
        ("cache_write_tokens", usage.cache_write_tokens),
    ]) {
        fields["input_tokens_details"] = input;
    }
    if let Some(output) = present(&[("reasoning_tokens", usage.reasoning_tokens)]) {
        fields["output_tokens_details"] = output;
    }
    fields
        .as_object()
        .is_some_and(|fields| !fields.is_empty())
        .then_some(fields)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::frames;
    use crate::dialect::fixture::{answer, chosen, data};
    use crate::script::Usage;

    #[test]
    fn reasoning_then_text_then_calls_each_announced_streamed_and_done() {
        let usage = Usage {
            output_tokens: Some(7),
            cache_read_tokens: Some(3),
            ..Usage::default()
        };
        let answer = answer(&["a", "b"], &["c"], usage);
        let chosen = chosen();
        let frames = frames("gpt", &answer, &chosen);
        let kinds: Vec<String> = frames
            .iter()
            .map(|frame| data(frame)["type"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            kinds,
            [
                "response.created",
                "response.output_item.added",
                "response.reasoning_summary_text.delta",
                "response.reasoning_summary_text.delta",
                "response.output_item.done",
                "response.output_item.added",
                "response.output_text.delta",
                "response.output_item.done",
                "response.output_item.added",
                "response.function_call_arguments.delta",
                "response.output_item.done",
                "response.completed",
            ]
        );
        assert_eq!(frames.iter().filter(|frame| frame.piece).count(), 3);
        assert!(
            frames[2]
                .text
                .starts_with("event: response.reasoning_summary_text.delta\n")
        );
        let completed = data(&frames[11]);
        assert_eq!(completed["response"]["output"].as_array().unwrap().len(), 3);
        assert_eq!(
            completed["response"]["usage"],
            json!({"output_tokens": 7, "input_tokens_details": {"cached_tokens": 3}})
        );
    }

    #[test]
    fn an_answer_cut_at_its_output_limit_is_incomplete_for_max_output_tokens() {
        let mut cut = answer(&[], &["a"], Usage::default());
        cut.max_tokens = true;
        let frames = frames("gpt", &cut, &[]);
        let ended = data(&frames[frames.len() - 1]);
        assert_eq!(ended["type"], "response.incomplete");
        assert_eq!(
            ended["response"]["incomplete_details"]["reason"],
            "max_output_tokens"
        );
    }
}
