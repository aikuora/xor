//! Anthropic's Messages API, streamed: what rig 0.47.2's Messages decoder reads
//! (`providers/anthropic/streaming.rs`), for `anthropic`, at `POST /v1/messages`. Each event is
//! named and carries its `type`.

use serde_json::{Value, json};

use super::{Chosen, Frame, Said, named, present, text_of};
use crate::script::{Answer, Fail};

/// `answer` as Messages events: `message_start` with the input's counters, a thinking block whose
/// pieces are `thinking_delta`s, a text block whose pieces are `text_delta`s, a `tool_use` block
/// per choice with its input in one `input_json_delta`, then `message_delta` with the output's
/// counters and why it stopped, then `message_stop`.
pub fn frames(model: &str, answer: &Answer, chosen: &[Chosen]) -> Vec<Frame> {
    let message = json!({
        "id": "msg_model", "type": "message", "role": "assistant", "model": model,
        "content": [], "stop_reason": null, "stop_sequence": null, "usage": started(answer),
    });
    let mut frames = vec![named("message_start", json!({ "message": message }), false)];
    let mut blocks = Vec::new();
    if !answer.reasoning.is_empty() {
        let mut deltas: Vec<(Value, bool)> = (answer.reasoning.iter())
            .map(|piece| (json!({"type": "thinking_delta", "thinking": piece}), true))
            .collect();
        deltas.push((
            json!({"type": "signature_delta", "signature": "bGxt"}),
            false,
        ));
        blocks.push((json!({"type": "thinking", "thinking": ""}), deltas));
    }
    if !answer.text.is_empty() {
        let deltas = (answer.text.iter())
            .map(|piece| (json!({"type": "text_delta", "text": piece}), true))
            .collect();
        blocks.push((json!({"type": "text", "text": ""}), deltas));
    }
    for choice in chosen {
        let start = json!({"type": "tool_use", "id": choice.id, "name": choice.name, "input": {}});
        let delta = json!({"type": "input_json_delta", "partial_json": choice.input.to_string()});
        blocks.push((start, vec![(delta, false)]));
    }
    for (index, (start, deltas)) in blocks.into_iter().enumerate() {
        frames.push(named(
            "content_block_start",
            json!({"index": index, "content_block": start}),
            false,
        ));
        for (delta, piece) in deltas {
            let delta = json!({"index": index, "delta": delta});
            frames.push(named("content_block_delta", delta, piece));
        }
        frames.push(named(
            "content_block_stop",
            json!({ "index": index }),
            false,
        ));
    }
    let reason = if answer.max_tokens {
        "max_tokens"
    } else if chosen.is_empty() {
        "end_turn"
    } else {
        "tool_use"
    };
    let ended =
        json!({"delta": {"stop_reason": reason, "stop_sequence": null}, "usage": ended(answer)});
    frames.push(named("message_delta", ended, false));
    frames.push(named("message_stop", json!({}), false));
    frames
}

/// The counters `message_start` tells: rig reads the input as `input_tokens` plus the cache's
/// reads and writes beside it, so `input_tokens` is what the cache did not hold.
fn started(answer: &Answer) -> Value {
    let usage = &answer.usage;
    let uncached = usage.input_tokens.map(|input| {
        input
            .saturating_sub(usage.cache_read_tokens.unwrap_or(0))
            .saturating_sub(usage.cache_write_tokens.unwrap_or(0))
    });
    present(&[
        ("input_tokens", uncached),
        ("cache_read_input_tokens", usage.cache_read_tokens),
        ("cache_creation_input_tokens", usage.cache_write_tokens),
    ])
    .unwrap_or_else(|| json!({}))
}

/// The counters `message_delta` tells: the output, and the thinking within it.
fn ended(answer: &Answer) -> Value {
    let usage = &answer.usage;
    let mut ended = present(&[("output_tokens", usage.output_tokens)]).unwrap_or_else(|| json!({}));
    if let Some(thinking) = present(&[("thinking_tokens", usage.reasoning_tokens)]) {
        ended["output_tokens_details"] = thinking;
    }
    ended
}

/// What the request last says: its last message's tool result, or else its text.
pub fn last(request: &Value) -> Option<Said> {
    let content = &request.get("messages")?.as_array()?.last()?["content"];
    let result = content.as_array().and_then(|blocks| {
        blocks
            .iter()
            .find(|block| block["type"] == "tool_result")
            .map(|block| Said::Result(text_of(&block["content"])))
    });
    Some(result.unwrap_or_else(|| Said::Asked(text_of(content))))
}

/// Anthropic's error: `{"type": "error", "error": {"type", "message"}}`, an input too long told
/// by its message, which starts `prompt is too long`.
pub fn failure(fail: Fail) -> (u16, Value) {
    let (status, kind, message) = match fail {
        Fail::InputTooLong => (
            400,
            "invalid_request_error",
            "prompt is too long: 250000 tokens > 200000 maximum",
        ),
        Fail::Status(401) => (401, "authentication_error", "invalid x-api-key"),
        Fail::Status(429) => (
            429,
            "rate_limit_error",
            "Number of requests has exceeded your rate limit.",
        ),
        Fail::Status(status @ (503 | 529)) => (status, "overloaded_error", "Overloaded"),
        Fail::Status(status) if status >= 500 => (status, "api_error", "Internal server error"),
        Fail::Status(status) => (status, "invalid_request_error", "The request was refused."),
    };
    let body = json!({"type": "error", "error": {"type": kind, "message": message}});
    (status, body)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{failure, frames};
    use crate::dialect::fixture::{answer, chosen, data};
    use crate::script::{Fail, Usage};

    #[test]
    fn thinking_text_and_calls_are_blocks_in_order_with_the_usage_rig_reads_back() {
        let usage = Usage {
            input_tokens: Some(100),
            output_tokens: Some(9),
            cache_read_tokens: Some(30),
            cache_write_tokens: Some(20),
            reasoning_tokens: Some(4),
        };
        let answer = answer(&["a"], &["b", "c"], usage);
        let chosen = chosen();
        let frames = frames("claude", &answer, &chosen);
        let read: Vec<Value> = frames.iter().map(data).collect();
        assert_eq!(
            read[0]["message"]["usage"],
            json!({
                "input_tokens": 50, "cache_read_input_tokens": 30,
                "cache_creation_input_tokens": 20,
            })
        );
        assert_eq!(
            read[2]["delta"],
            json!({"type": "thinking_delta", "thinking": "a"})
        );
        assert_eq!(read[6]["delta"]["text"], "b");
        assert_eq!(read[9]["content_block"]["name"], "t");
        assert_eq!(read[10]["delta"]["partial_json"], r#"{"q":1}"#);
        let ended = &read[read.len() - 2];
        assert_eq!(ended["delta"]["stop_reason"], "tool_use");
        assert_eq!(
            ended["usage"],
            json!({"output_tokens": 9, "output_tokens_details": {"thinking_tokens": 4}})
        );
        assert_eq!(frames.iter().filter(|frame| frame.piece).count(), 3);
    }

    #[test]
    fn an_answer_cut_at_its_output_limit_stops_for_max_tokens() {
        let mut cut = answer(&[], &["a"], Usage::default());
        cut.max_tokens = true;
        let frames = frames("claude", &cut, &[]);
        let ended = data(&frames[frames.len() - 2]);
        assert_eq!(ended["delta"]["stop_reason"], "max_tokens");
    }

    #[test]
    fn an_input_too_long_is_told_by_its_message() {
        let (status, body) = failure(Fail::InputTooLong);
        assert_eq!(status, 400);
        assert_eq!(body["error"]["type"], "invalid_request_error");
        assert!(
            body["error"]["message"]
                .as_str()
                .unwrap()
                .starts_with("prompt is too long")
        );
        assert_eq!(
            failure(Fail::Status(401)).1["error"]["type"],
            "authentication_error"
        );
    }
}
