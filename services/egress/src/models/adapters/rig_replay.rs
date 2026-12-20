//! What a provider needs back of a turn, kept as the answer's `replay` in this adapter's own
//! format, never rig's, so a release of rig reads a turn kept before it, or drops what it no longer
//! understands of it.

use std::borrow::Cow;

use protocol::Choice;
use rig_core::completion::Message as RigMessage;
use rig_core::message::{AssistantContent, AssistantMessage, Opaque, Origin, Reasoning, ToolName};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The version of what this adapter keeps in a replay. One of another version is ignored.
const REPLAY_VERSION: u64 = 1;

/// What this adapter keeps of a turn: who made it, which rig sends a provider's items back only to
/// when it is the same wire, provider and model, with the fingerprint of what it was made under,
/// for a provider that ties its items to them; and its blocks in their order, each with the item
/// the provider sent, in the provider's own shape.
#[derive(Debug, Serialize, Deserialize)]
struct Turn {
    version: u64,
    api: String,
    provider: String,
    model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<String>,
    blocks: Vec<Block>,
}

/// One block of a kept turn.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Block {
    Text {
        text: String,
        item: Option<Value>,
    },
    Reasoning {
        text: String,
        redacted: bool,
        item: Option<Value>,
        /// Where the item holds the provider's signature or encrypted reasoning.
        blob: Option<String>,
    },
    /// A call, by the id of its choice and the tool the provider was told it by.
    Call {
        choice: String,
        tool: String,
        item: Option<Value>,
    },
    Opaque {
        item: Value,
        replay: bool,
    },
}

impl Turn {
    /// What `replay` keeps, when this adapter wrote it in this version.
    fn read(replay: &Value) -> Option<Self> {
        (replay.get("version")? == REPLAY_VERSION)
            .then(|| serde_json::from_value(replay.clone()).ok())
            .flatten()
    }

    /// Whether this is the turn of `text` and `choices`: its text the same, and its calls those
    /// choices, in their order.
    fn fits(&self, text: &str, choices: &[Choice]) -> bool {
        let written: String = self
            .blocks
            .iter()
            .filter_map(|block| match block {
                Block::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let calls = self.blocks.iter().filter_map(|block| match block {
            Block::Call { choice, .. } => Some(choice.as_str()),
            _ => None,
        });
        written == text && calls.eq(choices.iter().map(|choice| choice.id.as_str()))
    }
}

/// The model's turn that wrote `text` and chose `choices`, as its provider sent it when `replay`
/// still fits them: every block in its order, with the provider's item, under the origin rig sends
/// a provider's items back only to. Otherwise, or with a replay this adapter does not read, the
/// turn of its text and its calls alone. `None` when a choice names no tool.
pub fn turn(text: &str, choices: &[Choice], replay: &Value) -> Option<AssistantMessage> {
    let Some(kept) = Turn::read(replay).filter(|kept| kept.fits(text, choices)) else {
        return plain(text, choices);
    };
    let content: Option<Vec<_>> = (kept.blocks.into_iter())
        .map(|block| replayed(block, choices))
        .collect();
    let mut origin = Origin::new(kept.api, kept.provider, kept.model);
    origin.context = kept
        .context
        .and_then(|context| serde_json::from_value(Value::String(context)).ok());
    Some(AssistantMessage::new(content?).with_origin(origin))
}

/// The call of `choice`; `None` when it names no tool.
fn call(choice: &Choice) -> Option<AssistantContent> {
    let name = ToolName::new(choice.tool.as_str()).ok()?;
    Some(AssistantContent::tool_call(
        &choice.id,
        name,
        choice.input.clone(),
    ))
}

/// The turn of `text` and the calls of `choices` alone. A turn of only calls carries no text; one
/// of no call keeps its text, even empty.
fn plain(text: &str, choices: &[Choice]) -> Option<AssistantMessage> {
    let text =
        (!text.is_empty() || choices.is_empty()).then(|| AssistantContent::text(text.to_owned()));
    let calls: Option<Vec<_>> = choices.iter().map(call).collect();
    Some(AssistantMessage::new(
        text.into_iter().chain(calls?).collect(),
    ))
}

/// One kept block as rig sends it back; `None` when it is a call of no choice.
fn replayed(block: Block, choices: &[Choice]) -> Option<AssistantContent> {
    Some(match block {
        Block::Text { text, item } => native(AssistantContent::text(text), item),
        Block::Reasoning {
            text,
            redacted,
            item,
            blob,
        } => reasoning(text, redacted, item, blob),
        Block::Call { choice, tool, item } => {
            let choice = choices.iter().find(|chosen| chosen.id == choice)?;
            // An item that named the call by another tool answers to no tool of this call.
            native(call(choice)?, item.filter(|_| choice.tool == tool))
        }
        Block::Opaque { item, replay } => AssistantContent::Opaque(Opaque { item, replay }),
    })
}

/// A reasoning block, with the provider's item and where it holds its signature.
fn reasoning(
    text: String,
    redacted: bool,
    item: Option<Value>,
    blob: Option<String>,
) -> AssistantContent {
    let reasoning = Reasoning {
        redacted,
        ..Reasoning::new(text)
    };
    let mut block = native(AssistantContent::Reasoning(reasoning), item);
    if let AssistantContent::Reasoning(Reasoning {
        native: Some(native),
        ..
    }) = &mut block
    {
        native.blob_slot = blob.map(Cow::Owned);
    }
    block
}

/// `block` holding `item`, the provider's, when there is one.
fn native(block: AssistantContent, item: Option<Value>) -> AssistantContent {
    match item {
        Some(item) => block.with_native(item),
        None => block,
    }
}

/// What the provider needs back of the turn `message` is, or `null`, when no block holds an item of
/// the provider's.
pub fn kept(message: Option<RigMessage>) -> Value {
    let Some(RigMessage::Assistant(turn)) = message else {
        return Value::Null;
    };
    let Some(origin) = turn.origin else {
        return Value::Null;
    };
    if turn
        .content
        .iter()
        .all(|block| block.native_item().is_none())
    {
        return Value::Null;
    }
    let blocks = turn.content.iter().filter_map(block_of).collect();
    let context = origin
        .context
        .and_then(|context| serde_json::to_value(context).ok())
        .and_then(|context| context.as_str().map(str::to_owned));
    let kept = Turn {
        version: REPLAY_VERSION,
        api: origin.api.as_str().to_owned(),
        provider: origin.provider,
        model: origin.model,
        context,
        blocks,
    };
    serde_json::to_value(kept).unwrap_or(Value::Null)
}

/// The block `content` keeps, none for what is no part of a conversation of the platform's, such as
/// an image the model drew.
fn block_of(content: &AssistantContent) -> Option<Block> {
    let item = content.native_item().cloned();
    Some(match content {
        AssistantContent::Text(text) => Block::Text {
            text: text.text.clone(),
            item,
        },
        AssistantContent::Reasoning(reasoning) => Block::Reasoning {
            text: reasoning.text.clone(),
            redacted: reasoning.redacted,
            blob: reasoning
                .native
                .as_ref()
                .and_then(|native| native.blob_slot.as_deref().map(str::to_owned)),
            item,
        },
        AssistantContent::ToolCall(call) => Block::Call {
            choice: call.id.wire().into_owned(),
            tool: call.function.name.as_str().to_owned(),
            item,
        },
        AssistantContent::Opaque(opaque) => Block::Opaque {
            item: opaque.item.clone(),
            replay: opaque.replay,
        },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use rig_core::message::Api;
    use serde_json::json;

    use super::*;

    fn choice() -> Choice {
        Choice {
            id: "toolu_1".to_owned(),
            tool: "add_note".to_owned(),
            input: json!({"text": "hello"}),
        }
    }

    #[test]
    fn a_turn_with_the_provider_s_items_is_kept_and_sent_back_as_it_came() {
        let item = json!({"type": "tool_use", "id": "toolu_1"});
        let block = AssistantContent::tool_call(
            "toolu_1",
            ToolName::new("add_note").unwrap(),
            json!({"text": "hello"}),
        )
        .with_native(item.clone());
        let origin = Origin::new(Api::from("anthropic-messages"), "anthropic", "claude");
        let message = RigMessage::Assistant(AssistantMessage::new(vec![block]).with_origin(origin));
        let replay = kept(Some(message));
        assert_eq!(replay["version"], 1);
        let back = turn("", &[choice()], &replay).unwrap();
        assert_eq!(back.content[0].native_item(), Some(&item));
        assert_eq!(back.origin.unwrap().provider, "anthropic");
    }

    #[test]
    fn a_replay_that_no_longer_fits_its_turn_sends_the_turn_alone() {
        let back = turn("hello", &[choice()], &json!({"version": 9})).unwrap();
        assert_eq!(back.content.len(), 2);
        assert!(back.origin.is_none());
        assert_eq!(kept(None), Value::Null);
    }
}
