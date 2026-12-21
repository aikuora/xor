//! What the model reads in a turn: the agent's instructions, each earlier turn as its message and
//! one answer that names each tool it ran and how that ended, never a tool's output, then the
//! current turn whole, with the tools the turn offers.

use std::collections::HashMap;

use protocol::{Message, ModelCall, Tool, ToolResult};
use serde_json::Value;

use super::AgentSpec;
use super::attempts::Answer;
use super::events::{Event, Kept};

/// The most messages a model call carries, as the outbound requests contract allows.
const MESSAGES_MAX: usize = 1024;
/// The most messages of the current turn: its message, and each of its answers with its results.
const TURN_MESSAGES_MAX: usize = 1 + 2 * 16;
/// The most earlier turns the model reads, the newest ones, each two messages.
const EARLIER_TURNS_MAX: usize = (MESSAGES_MAX - TURN_MESSAGES_MAX) / 2;

/// An answer of the current turn, with what each tool it chose gave.
#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub answer: Answer,
    pub results: Vec<ToolResult>,
}

/// What an earlier turn said: its message, a line per tool it ran, and how it ended.
#[derive(Default)]
struct Earlier {
    turn: u32,
    message: String,
    ran: Vec<String>,
    answer: Option<String>,
    ended: Option<String>,
}

impl Earlier {
    fn take(&mut self, event: &Event, tools: &mut HashMap<String, String>) {
        match event {
            Event::Message { text, .. } => text.clone_into(&mut self.message),
            Event::ToolCall {
                tool_call_id, tool, ..
            } => {
                tools.insert(tool_call_id.clone(), tool.clone());
            }
            Event::ToolResult {
                tool_call_id,
                error,
                ..
            } => {
                let tool = tools.get(tool_call_id).map_or("a tool", String::as_str);
                self.ran.push(match error {
                    None => format!("[{tool} returned]"),
                    Some(error) => format!("[{tool} failed: {}]", error.code),
                });
            }
            Event::Answer { text, .. } => self.answer = Some(text.clone()),
            Event::TurnEnded { reason, .. } if reason == "answered" => {
                self.ended = Some(self.answer.clone().unwrap_or_default());
            }
            Event::TurnEnded { reason, .. } => {
                self.ended = Some(format!("[the turn ended: {reason}]"));
            }
            Event::AttemptDropped { .. } | Event::ToolWaiting { .. } => {}
        }
    }

    fn messages(self) -> [Message; 2] {
        let ended = self
            .ended
            .unwrap_or_else(|| "[the turn did not end]".to_owned());
        let text = if self.ran.is_empty() {
            ended
        } else {
            format!("{}\n\n{ended}", self.ran.join("\n"))
        };
        [
            Message::User { text: self.message },
            Message::Assistant {
                text,
                choices: Vec::new(),
                replay: Value::Null,
            },
        ]
    }
}

/// The turns before `current`, oldest first, as `past` keeps them.
fn earlier(past: &[Kept], current: u32) -> Vec<Earlier> {
    let mut turns: Vec<Earlier> = Vec::new();
    let mut tools = HashMap::new();
    for kept in past.iter().filter(|kept| kept.turn < current) {
        if turns.last().is_none_or(|last| last.turn != kept.turn) {
            turns.push(Earlier {
                turn: kept.turn,
                ..Earlier::default()
            });
        }
        if let Some(last) = turns.last_mut() {
            last.take(&kept.event, &mut tools);
        }
    }
    turns
}

/// The message of the turn `current`, as `past` keeps it.
pub fn message_of(past: &[Kept], current: u32) -> Option<&str> {
    past.iter()
        .filter(|kept| kept.turn == current)
        .find_map(|kept| match &kept.event {
            Event::Message { text, .. } => Some(text.as_str()),
            _ => None,
        })
}

/// The model call of the turn `current` of a session whose events are `past`, after its answers
/// `done`, offering `offered`. With `trim`, the oldest half of the earlier turns is left out, as
/// after an input longer than the model reads.
pub fn conversation(
    agent: &AgentSpec,
    offered: &[Tool],
    (past, current): (&[Kept], u32),
    done: &[Done],
    trim: bool,
) -> ModelCall {
    let mut turns = earlier(past, current);
    let mut dropped = turns.len().saturating_sub(EARLIER_TURNS_MAX);
    if trim {
        dropped = dropped.max(turns.len() / 2);
    }
    turns.drain(..dropped);
    let mut messages: Vec<Message> = turns.into_iter().flat_map(Earlier::messages).collect();
    messages.push(Message::User {
        text: message_of(past, current).unwrap_or_default().to_owned(),
    });
    for each in done {
        messages.push(Message::Assistant {
            text: each.answer.text.clone(),
            choices: each.answer.choices.clone(),
            replay: each.answer.replay.clone(),
        });
        messages.push(Message::Results {
            results: each.results.clone(),
        });
    }
    ModelCall {
        instructions: agent.instructions.clone(),
        messages,
        tools: offered.to_vec(),
        output: agent.output,
        reasoning: agent.reasoning,
    }
}

#[cfg(test)]
mod tests {
    use protocol::{Choice, Finish, ModelProvider, ProviderKind, Returned};
    use serde_json::json;

    use super::*;

    fn kept(turn: u32, event: Event) -> Kept {
        Kept {
            seq: 0,
            turn,
            at: String::new(),
            event,
        }
    }

    fn message(turn: u32, text: &str) -> Kept {
        kept(
            turn,
            Event::Message {
                id: format!("m{turn}"),
                text: text.to_owned(),
            },
        )
    }

    fn ended(turn: u32, reason: &str) -> Kept {
        kept(
            turn,
            Event::TurnEnded {
                reason: reason.to_owned(),
                code: None,
            },
        )
    }

    fn agent() -> AgentSpec {
        AgentSpec {
            instructions: "You keep notes.".to_owned(),
            provider: ModelProvider {
                name: "anthropic".to_owned(),
                kind: ProviderKind::Anthropic,
            },
            model: "claude-sonnet-4-5".to_owned(),
            reasoning: None,
            output: 8192,
            tools: Vec::new(),
        }
    }

    fn user(text: &str) -> Message {
        Message::User {
            text: text.to_owned(),
        }
    }

    fn assistant(text: &str) -> Message {
        Message::Assistant {
            text: text.to_owned(),
            choices: Vec::new(),
            replay: Value::Null,
        }
    }

    /// A first turn that added a note and answered, a second the key's revocation ended, and a
    /// third under way.
    fn past() -> Vec<Kept> {
        let call = Event::ToolCall {
            tool_call_id: "t1/a1/c1".to_owned(),
            tool: "add_note".to_owned(),
            input: json!({"text": "secret"}),
        };
        let result = Event::ToolResult {
            tool_call_id: "t1/a1/c1".to_owned(),
            state: "succeeded".to_owned(),
            output: Some(json!({"id": 1, "text": "secret"})),
            error: None,
        };
        let answer = Event::Answer {
            text: "Added.".to_owned(),
            finish: "stop".to_owned(),
        };
        vec![
            message(1, "add a note secret"),
            kept(1, call),
            kept(1, result),
            kept(1, answer),
            ended(1, "answered"),
            message(2, "list my notes"),
            ended(2, "key_revoked"),
            message(3, "and now?"),
        ]
    }

    #[test]
    fn earlier_turns_are_each_message_and_one_answer_without_any_tool_output() {
        let call = conversation(&agent(), &[], (&past(), 3), &[], false);
        assert_eq!(call.instructions, "You keep notes.");
        assert_eq!(
            call.messages,
            [
                user("add a note secret"),
                assistant("[add_note returned]\n\nAdded."),
                user("list my notes"),
                assistant("[the turn ended: key_revoked]"),
                user("and now?"),
            ]
        );
    }

    #[test]
    fn the_current_turn_is_whole_with_each_answer_and_its_results() {
        let choice = Choice {
            id: "toolu_01".to_owned(),
            tool: "list_notes".to_owned(),
            input: json!({}),
        };
        let done = Done {
            answer: Answer {
                text: String::new(),
                choices: vec![choice.clone()],
                replay: json!({"blocks": []}),
                finish: Finish::ToolCalls,
            },
            results: vec![ToolResult::Returned(Returned {
                choice: "toolu_01".to_owned(),
                output: json!([]),
            })],
        };
        let call = conversation(
            &agent(),
            &[],
            (&past()[..1], 1),
            std::slice::from_ref(&done),
            false,
        );
        assert_eq!(call.messages.len(), 3);
        assert_eq!(
            call.messages[1],
            Message::Assistant {
                text: String::new(),
                choices: vec![choice],
                replay: json!({"blocks": []}),
            }
        );
        assert_eq!(
            call.messages[2],
            Message::Results {
                results: done.results
            }
        );
    }

    #[test]
    fn trimming_drops_the_oldest_half_of_earlier_turns() {
        let call = conversation(&agent(), &[], (&past(), 3), &[], true);
        assert_eq!(
            call.messages,
            [
                user("list my notes"),
                assistant("[the turn ended: key_revoked]"),
                user("and now?"),
            ]
        );
    }

    #[test]
    fn a_failed_tool_is_named_with_its_code_and_a_turn_that_never_ended_says_so() {
        let failed = Event::ToolResult {
            tool_call_id: "t1/a1/c1".to_owned(),
            state: "failed".to_owned(),
            output: None,
            error: Some(super::super::events::Failure {
                code: "no_grant".to_owned(),
                parameters: json!({}),
            }),
        };
        let past = [message(1, "hello"), kept(1, failed), message(2, "again")];
        let call = conversation(&agent(), &[], (&past, 2), &[], false);
        assert_eq!(
            call.messages[1],
            assistant("[a tool failed: no_grant]\n\n[the turn did not end]")
        );
    }
}
