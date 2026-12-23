//! A session's durable events, its content, each kept once with a gap-free sequence: a message,
//! a whole answer, an attempt whose shown text is dropped, a tool call, its wait for approval with
//! the interface tree the approval is shown in, its result, and the end of a turn with its reason.

use protocol::{ToolError, one_of};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use utoipa::openapi::schema::Object;

use crate::trees::InterfaceTree;

/// Why a turn ended, each named so the app can show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stop {
    /// The model answered without choosing a tool.
    Answered,
    /// The model would have needed more answers than a turn allows.
    TooManyAnswers,
    /// One answer chose more tools than an answer may.
    TooManyToolCalls,
    /// The turn spent more time than it may, not counting its waits for runs, or was taken up
    /// again more often than it may after its lease ran out.
    TurnTooLong,
    /// The answer was cut at the model's output limit.
    OutputLimit,
    /// No key was ever entered for the provider's name and kind.
    KeyMissing,
    /// The provider's last key for its name and kind was revoked.
    KeyRevoked,
    /// The provider failed, with the code it or `egress` named.
    ProviderFailed(String),
    /// No active version declares the session's agent any more.
    AgentGone,
}

/// Every reason a turn ends with, as the contract names them.
pub const REASONS: [&str; 9] = [
    "answered",
    "too_many_answers",
    "too_many_tool_calls",
    "turn_too_long",
    "output_limit",
    "key_missing",
    "key_revoked",
    "provider_failed",
    "agent_gone",
];

impl Stop {
    pub fn reason(&self) -> &'static str {
        match self {
            Self::Answered => REASONS[0],
            Self::TooManyAnswers => REASONS[1],
            Self::TooManyToolCalls => REASONS[2],
            Self::TurnTooLong => REASONS[3],
            Self::OutputLimit => REASONS[4],
            Self::KeyMissing => REASONS[5],
            Self::KeyRevoked => REASONS[6],
            Self::ProviderFailed(_) => REASONS[7],
            Self::AgentGone => REASONS[8],
        }
    }

    /// The event that ends the turn.
    pub fn event(&self) -> Event {
        let code = match self {
            Self::ProviderFailed(code) => Some(code.clone()),
            _ => None,
        };
        Event::TurnEnded {
            reason: self.reason().to_owned(),
            code,
        }
    }
}

fn reasons() -> Object {
    one_of(&REASONS)
}

fn results() -> Object {
    one_of(&["succeeded", "failed"])
}

/// Why a tool failed, as its result event keeps it: its code and what the code says it with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolFailure, examples(json!({"code": "no_grant", "parameters": {"tool": "add_note"}})))]
pub struct Failure {
    pub code: String,
    pub parameters: Value,
}

impl From<&ToolError> for Failure {
    fn from(error: &ToolError) -> Self {
        Self {
            code: error.code.clone(),
            parameters: error.parameters.clone(),
        }
    }
}

impl From<&Failure> for ToolError {
    fn from(failure: &Failure) -> Self {
        Self {
            code: failure.code.clone(),
            parameters: failure.parameters.clone(),
        }
    }
}

/// One durable event of a session, by its `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
#[schema(as = SessionEventKind, examples(
    json!({"type": "message", "id": "7b1e3c5a-2d4f-4e6a-9b8c-0d1e2f3a4b5c", "text": "Hi."}),
    json!({"type": "tool_result", "tool_call_id": "t1/a1/c1", "state": "failed",
           "error": {"code": "no_grant", "parameters": {"tool": "add_note"}}}),
    json!({"type": "turn_ended", "reason": "provider_failed", "code": "rate_limited"})
))]
pub enum Event {
    /// What the app wrote, by the id it gave it.
    Message {
        #[schema(format = "uuid")]
        id: String,
        text: String,
    },
    /// A whole answer of the model, once it is recorded, and why it ended.
    Answer { text: String, finish: String },
    /// The live text pieces of this session step belong to an attempt that was lost: drop them.
    AttemptDropped { session_step: String },
    /// A tool the model chose, with its whole input, once its answer is recorded.
    ToolCall {
        tool_call_id: String,
        tool: String,
        input: Value,
    },
    /// A call of the tool call's run writes, and waits for this approval, shown in this tree,
    /// which the person who asked answers with one of its actions and its version; one for each
    /// such call.
    ToolWaiting {
        tool_call_id: String,
        #[schema(format = "uuid")]
        approval_id: String,
        tree: InterfaceTree,
    },
    /// What the tool gave the model: its output, or its error.
    ToolResult {
        tool_call_id: String,
        #[schema(schema_with = results)]
        state: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output: Option<Value>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<Failure>,
    },
    /// The turn ended, for this reason; `provider_failed` names the provider's code.
    TurnEnded {
        #[schema(schema_with = reasons)]
        reason: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
}

impl Event {
    /// The kind it is kept as.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Message { .. } => "message",
            Self::Answer { .. } => "answer",
            Self::AttemptDropped { .. } => "attempt_dropped",
            Self::ToolCall { .. } => "tool_call",
            Self::ToolWaiting { .. } => "tool_waiting",
            Self::ToolResult { .. } => "tool_result",
            Self::TurnEnded { .. } => "turn_ended",
        }
    }
}

/// An event as kept: its sequence in the session, its turn, when it was kept, and what it says.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    pub seq: i64,
    pub turn: u32,
    pub at: String,
    pub event: Event,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_stop_names_its_reason_and_only_a_provider_failure_its_code() {
        let stops = [
            Stop::Answered,
            Stop::TooManyAnswers,
            Stop::TooManyToolCalls,
            Stop::TurnTooLong,
            Stop::OutputLimit,
            Stop::KeyMissing,
            Stop::KeyRevoked,
            Stop::ProviderFailed("rate_limited".to_owned()),
            Stop::AgentGone,
        ];
        let named: Vec<&str> = stops.iter().map(Stop::reason).collect();
        assert_eq!(named, REASONS);
        assert_eq!(
            serde_json::to_value(stops[7].event()).unwrap(),
            json!({"type": "turn_ended", "reason": "provider_failed", "code": "rate_limited"})
        );
        assert_eq!(
            serde_json::to_value(Stop::KeyRevoked.event()).unwrap(),
            json!({"type": "turn_ended", "reason": "key_revoked"})
        );
    }

    #[test]
    fn an_event_reads_back_as_it_was_kept() {
        let event = Event::ToolResult {
            tool_call_id: "t1/a1/c1".to_owned(),
            state: "failed".to_owned(),
            output: None,
            error: Some(Failure {
                code: "not_offered".to_owned(),
                parameters: json!({}),
            }),
        };
        let kept = serde_json::to_value(&event).unwrap();
        assert_eq!(kept["type"], event.kind());
        assert_eq!(serde_json::from_value::<Event>(kept).unwrap(), event);
    }
}
