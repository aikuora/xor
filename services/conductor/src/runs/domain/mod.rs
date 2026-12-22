//! The rules of a run, without I/O: its states, the effect an approval covers, and, in `calls`,
//! which of the calls a running run asks for may leave.

mod calls;

use std::borrow::Cow;

use serde_json::{Value, json};

pub use calls::{CallFacts, Refusal, Sent, judge};

use crate::governance::ToolName;
use crate::ids::{AgentSessionId, RunId};

/// Where a run stands. Only a `Queued` run is handed out, and only a `Running` one may make its
/// calls or finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Waiting,
    Queued,
    Running,
    Succeeded,
    Failed,
}

impl RunState {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "waiting" => Some(Self::Waiting),
            "queued" => Some(Self::Queued),
            "running" => Some(Self::Running),
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }

    /// Every state, in the order a run goes through them.
    pub const ALL: [Self; 5] = [
        Self::Waiting,
        Self::Queued,
        Self::Running,
        Self::Succeeded,
        Self::Failed,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }

    /// A call that needs approval starts waiting; one that does not is queued at once.
    /// Whether the run ended, so it makes no call any more.
    pub fn ended(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed)
    }

    pub fn first(needs_approval: bool) -> Self {
        if needs_approval {
            Self::Waiting
        } else {
            Self::Queued
        }
    }
}

/// How a run ended, as `sandbox` reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Succeeded,
    Failed,
}

impl Outcome {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            _ => None,
        }
    }

    pub fn state(self) -> RunState {
        match self {
            Self::Succeeded => RunState::Succeeded,
            Self::Failed => RunState::Failed,
        }
    }
}

/// The exact effect an approval covers: the tool and the input it would run with.
pub fn exact_effect(tool: &ToolName, input: &Value) -> Value {
    json!({ "tool": tool.as_str(), "input": input })
}

/// Whether a value holds a NUL character, in a text or a key: PostgreSQL keeps none in text or
/// JSON, so such an input is refused before it is stored.
pub fn holds_nul(value: &Value) -> bool {
    match value {
        Value::String(text) => text.contains('\0'),
        Value::Array(items) => items.iter().any(holds_nul),
        Value::Object(fields) => fields
            .iter()
            .any(|(key, item)| key.contains('\0') || holds_nul(item)),
        _ => false,
    }
}

/// An output as it is stored: each NUL character, which PostgreSQL cannot keep, becomes U+FFFD.
pub fn storable(output: &str) -> Cow<'_, str> {
    if output.contains('\0') {
        Cow::Owned(output.replace('\0', "\u{FFFD}"))
    } else {
        Cow::Borrowed(output)
    }
}

/// A run handed out to `sandbox`: its tool and the input it runs with.
#[derive(Debug, Clone, PartialEq)]
pub struct Work {
    pub run: RunId,
    pub tool: ToolName,
    pub input: Value,
}

/// A run that just ended, and the step of the session that started it, if one did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub run: RunId,
    pub session: Option<(AgentSessionId, String)>,
}

/// A tool call as its caller reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCallView {
    pub tool: String,
    pub state: RunState,
    pub output: Option<String>,
}

/// A run a session's step started: the run, its session step, its tool, where it stands, its
/// output once it ended, and when it was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRun {
    pub run: RunId,
    pub step: String,
    pub tool: String,
    pub state: RunState,
    pub output: Option<String>,
    pub created_at: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nul_anywhere_in_an_input_is_found() {
        assert!(!holds_nul(&json!({"text": "hello", "list": [1, "two"]})));
        assert!(holds_nul(&json!({"text": "a\0b"})));
        assert!(holds_nul(&json!({"list": [{"deep": "\0"}]})));
        assert!(holds_nul(&json!({"a\0": 1})));
    }

    #[test]
    fn an_output_is_stored_without_nul() {
        assert_eq!(storable("a\0b"), "a\u{FFFD}b");
        assert!(matches!(storable("plain"), Cow::Borrowed("plain")));
    }

    #[test]
    fn only_a_call_that_needs_approval_waits() {
        assert_eq!(RunState::first(true), RunState::Waiting);
        assert_eq!(RunState::first(false), RunState::Queued);
    }

    #[test]
    fn states_and_outcomes_read_back() {
        for state in [
            RunState::Waiting,
            RunState::Queued,
            RunState::Running,
            RunState::Succeeded,
            RunState::Failed,
        ] {
            assert_eq!(RunState::parse(state.as_str()), Some(state));
        }
        assert_eq!(
            Outcome::parse("failed").map(Outcome::state),
            Some(RunState::Failed)
        );
        assert_eq!(Outcome::parse("running"), None);
    }

    #[test]
    fn the_effect_names_the_tool_and_its_input() {
        let tool = ToolName::parse("add_note").unwrap();
        let input = json!({"text": "hello"});
        assert_eq!(
            exact_effect(&tool, &input),
            json!({"tool": "add_note", "input": {"text": "hello"}})
        );
    }

    #[test]
    fn every_state_is_in_all() {
        // A new state does not compile here until it is matched: give it the next position and
        // add it there to `ALL`, which lists the states the platform schema declares.
        let index = |state: RunState| match state {
            RunState::Waiting => 0,
            RunState::Queued => 1,
            RunState::Running => 2,
            RunState::Succeeded => 3,
            RunState::Failed => 4,
        };
        for (position, state) in RunState::ALL.into_iter().enumerate() {
            assert_eq!(index(state), position);
        }
    }
}

/// A run's tool, and whether the run ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunCall {
    pub tool: ToolName,
    pub ended: bool,
}
