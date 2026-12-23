//! The rules of a run, without I/O: its states, the effect an approval of one of its steps covers,
//! the version whose component it runs, and, in `calls`, which of the calls a running run asks for
//! may leave, each a step of the run, its facts in the canonical form `protocol` gives them.

mod calls;

use std::borrow::Cow;

use serde_json::{Value, json};

pub use calls::{
    CallFacts, Next, Refusal, Sent, Step, StepDecision, StepState, Steps, judge, next,
};
pub use protocol::{FactsError, canonical};

use crate::governance::{Endpoint, ToolName};
use crate::ids::{AgentSessionId, ApprovalId, PersonId, RunId, VersionId};

/// Where a run stands. Only a `Queued` run is handed out, and only a `Running` one may make its
/// calls or finish. A run whose attempt ended at a call that waits for its approval is `Waiting`
/// until it is queued again, or ends `Rejected` or `Expired` when the person who asked rejects the
/// call or lets its approval expire; one whose replay differed from its saved steps ended
/// `Diverged`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Waiting,
    Queued,
    Running,
    Succeeded,
    Failed,
    Diverged,
    Rejected,
    Expired,
}

impl RunState {
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == text)
    }

    /// Every state, in the order a run goes through them.
    pub const ALL: [Self; 8] = [
        Self::Waiting,
        Self::Queued,
        Self::Running,
        Self::Succeeded,
        Self::Failed,
        Self::Diverged,
        Self::Rejected,
        Self::Expired,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Diverged => "diverged",
            Self::Rejected => "rejected",
            Self::Expired => "expired",
        }
    }

    /// Whether the run ended, so it makes no call any more.
    pub fn ended(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Diverged | Self::Rejected | Self::Expired
        )
    }

    /// What a run that ended because its step was not approved gives as its output, so its tool
    /// call and its session's agent say why; `None` for any other state.
    pub fn unapproved(self) -> Option<&'static str> {
        match self {
            Self::Rejected => Some("the person who asked rejected the call, so nothing was sent"),
            Self::Expired => Some(
                "the call's approval expired before the person who asked answered it, so nothing \
                 was sent",
            ),
            _ => None,
        }
    }
}

/// How a run's attempt ended, as `sandbox` reports it: the tool returned or failed, which ends the
/// run; a call waits for its approval, which ends the attempt alone; or a replayed call differed
/// from its saved step, which ends the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Succeeded,
    Failed,
    Waiting,
    Diverged,
}

impl Outcome {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "succeeded" => Some(Self::Succeeded),
            "failed" => Some(Self::Failed),
            "waiting" => Some(Self::Waiting),
            "diverged" => Some(Self::Diverged),
            _ => None,
        }
    }

    /// The state the run takes when an attempt ends so; a waiting attempt's run waits, or is
    /// queued again once its step was approved.
    pub fn state(self) -> RunState {
        match self {
            Self::Succeeded => RunState::Succeeded,
            Self::Failed => RunState::Failed,
            Self::Waiting => RunState::Waiting,
            Self::Diverged => RunState::Diverged,
        }
    }
}

/// The exact effect the approval of a step covers: the tool, the call it makes, and its facts as
/// they will leave; none for an empty body. Facts that are no JSON are an error, so an approval
/// never covers less than leaves.
pub fn exact_effect(
    tool: &ToolName,
    endpoint: &Endpoint,
    facts: &str,
) -> Result<Value, serde_json::Error> {
    let facts = if facts.is_empty() {
        Value::Null
    } else {
        serde_json::from_str::<Value>(facts)?
    };
    Ok(json!({
        "tool": tool.as_str(),
        "connector": endpoint.connector,
        "endpoint": endpoint.name,
        "method": endpoint.method.as_str(),
        "path": endpoint.path,
        "facts": facts,
    }))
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

/// A run handed out to `sandbox`: its tool, the input it runs with, and its version, the project's
/// newest active one when its tool call was asked for; none for a project with no version.
#[derive(Debug, Clone, PartialEq)]
pub struct Work {
    pub run: RunId,
    pub tool: ToolName,
    pub input: Value,
    pub version: Option<VersionId>,
}

/// A run handed out, with the SHA-256 of the component its version's build kept, in lowercase
/// hexadecimal; none without a version, or for a version made active before its build kept one.
#[derive(Debug, Clone, PartialEq)]
pub struct HandedOut {
    pub work: Work,
    pub component_sha256: Option<String>,
}

/// A run that just ended, the step of the session that started it, if one did, and the person it
/// acts for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub run: RunId,
    pub session: Option<(AgentSessionId, String)>,
    pub person: Option<PersonId>,
}

/// A tool call as its caller reads it, with the person it acts for and, while it waits, the
/// approval it waits for.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolCallView {
    pub person: Option<PersonId>,
    pub tool: String,
    pub state: RunState,
    pub output: Option<String>,
    pub approval: Option<ApprovalId>,
}

/// A running run held for one of its calls: its tool, the person it acts for, and the session
/// step that started it, if one did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub tool: ToolName,
    pub person: Option<PersonId>,
    pub session: Option<(AgentSessionId, String)>,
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
    fn states_and_outcomes_read_back() {
        for state in RunState::ALL {
            assert_eq!(RunState::parse(state.as_str()), Some(state));
        }
        for outcome in [
            Outcome::Succeeded,
            Outcome::Failed,
            Outcome::Waiting,
            Outcome::Diverged,
        ] {
            assert_eq!(Outcome::parse(outcome.state().as_str()), Some(outcome));
        }
        assert_eq!(Outcome::parse("running"), None);
        assert!(RunState::Diverged.ended() && !RunState::Waiting.ended());
    }

    #[test]
    fn the_effect_names_the_tool_the_call_and_its_facts_and_facts_that_are_no_json_are_an_error() {
        let tool = ToolName::parse("add_note").unwrap();
        let endpoint = Endpoint {
            connector: "notes".to_owned(),
            name: "create".to_owned(),
            method: crate::governance::Method::Post,
            path: "/notes".to_owned(),
        };
        assert_eq!(
            exact_effect(&tool, &endpoint, r#"{"text":"hello"}"#).unwrap(),
            json!({"tool": "add_note", "connector": "notes", "endpoint": "create",
                "method": "POST", "path": "/notes", "facts": {"text": "hello"}})
        );
        assert_eq!(
            exact_effect(&tool, &endpoint, "").unwrap()["facts"],
            Value::Null
        );
        assert!(exact_effect(&tool, &endpoint, r#"{"text":"hel"#).is_err());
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
            RunState::Diverged => 5,
            RunState::Rejected => 6,
            RunState::Expired => 7,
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
