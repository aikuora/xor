//! The rules of a run, without I/O: its states, the effect an approval covers, and the one exact
//! call a running run may make.

use serde_json::{Value, json};

use crate::governance::{Endpoint, ToolName};
use crate::ids::RunId;

/// Where a run stands. Only a `Queued` run is handed out, and only a `Running` one may make its
/// call or finish.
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
pub fn effect(tool: &ToolName, input: &Value) -> Value {
    json!({ "tool": tool.as_str(), "input": input })
}

/// A run handed out to `sandbox`, with the one exact call it may make.
#[derive(Debug, Clone, PartialEq)]
pub struct Work {
    pub run: RunId,
    pub tool: ToolName,
    pub input: Value,
    pub endpoint: Endpoint,
}

/// A tool call as its caller reads it.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCallView {
    pub tool: String,
    pub state: RunState,
    pub output: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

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
            effect(&tool, &input),
            json!({"tool": "add_note", "input": {"text": "hello"}})
        );
    }
}
