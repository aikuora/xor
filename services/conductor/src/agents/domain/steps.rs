//! Session steps, named apart from a run's step: `t<turn>/a<answer>/<attempt>` for a model call
//! and `t<turn>/a<answer>/c<choice>` for a tool call, each number from 1; and the origin of each
//! event a step keeps, so a turn taken up again keeps none twice.

use std::fmt;

/// One attempt at one answer of the model in a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelStep {
    pub turn: u32,
    pub answer: u32,
    pub attempt: u32,
}

/// One tool the model chose in one answer of a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolStep {
    pub turn: u32,
    pub answer: u32,
    pub choice: u32,
}

impl fmt::Display for ModelStep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "t{}/a{}/{}",
            self.turn, self.answer, self.attempt
        )
    }
}

impl fmt::Display for ToolStep {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "t{}/a{}/c{}",
            self.turn, self.answer, self.choice
        )
    }
}

/// A step's number: 1 or more, written without a leading zero.
fn number(text: &str) -> Option<u32> {
    let formed = !text.starts_with('0') && text.bytes().all(|byte| byte.is_ascii_digit());
    formed.then(|| text.parse().ok()).flatten()
}

/// The turn and answer of `t<turn>/a<answer>/<rest>`, with the rest.
fn split(text: &str) -> Option<(u32, u32, &str)> {
    let mut parts = text.splitn(3, '/');
    let turn = number(parts.next()?.strip_prefix('t')?)?;
    let answer = number(parts.next()?.strip_prefix('a')?)?;
    Some((turn, answer, parts.next()?))
}

impl ModelStep {
    pub fn parse(text: &str) -> Option<Self> {
        let (turn, answer, attempt) = split(text)?;
        Some(Self {
            turn,
            answer,
            attempt: number(attempt)?,
        })
    }
}

impl ToolStep {
    pub fn parse(text: &str) -> Option<Self> {
        let (turn, answer, choice) = split(text)?;
        Some(Self {
            turn,
            answer,
            choice: number(choice.strip_prefix('c')?)?,
        })
    }
}

/// What every model step of `turn` starts with.
pub fn turn_prefix(turn: u32) -> String {
    format!("t{turn}/")
}

/// The origin of a message, by the id its client gave it.
pub fn message_origin(id: &str) -> String {
    format!("message/{id}")
}

/// The origin of the event `kind` a step keeps: its session step, or its turn's for what ends one.
pub fn origin(step: &impl fmt::Display, kind: &str) -> String {
    format!("{step}/{kind}")
}

/// The origin of the model's `answer`-th answer of `turn`.
pub fn answer_origin(turn: u32, answer: u32) -> String {
    format!("t{turn}/a{answer}/answer")
}

/// The origin of the event that ends `turn`.
pub fn end_origin(turn: u32) -> String {
    format!("t{turn}/turn_ended")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_step_is_its_turn_answer_and_attempt() {
        let step = ModelStep {
            turn: 3,
            answer: 2,
            attempt: 1,
        };
        assert_eq!(step.to_string(), "t3/a2/1");
        assert_eq!(ModelStep::parse("t3/a2/1"), Some(step));
        for malformed in [
            "t3/a2",
            "t3/a2/c1",
            "t0/a1/1",
            "t1/a01/1",
            "3/a2/1",
            "t1/a1/1/1",
        ] {
            assert_eq!(ModelStep::parse(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn a_tool_step_is_its_turn_answer_and_choice() {
        let step = ToolStep {
            turn: 1,
            answer: 4,
            choice: 16,
        };
        assert_eq!(step.to_string(), "t1/a4/c16");
        assert_eq!(ToolStep::parse("t1/a4/c16"), Some(step));
        for malformed in ["t1/a4/16", "t1/a4/c0", "t1/a4/c", "t1/c4/c1"] {
            assert_eq!(ToolStep::parse(malformed), None, "{malformed}");
        }
    }

    #[test]
    fn each_event_has_one_origin_per_step_and_kind() {
        let step = ToolStep {
            turn: 1,
            answer: 1,
            choice: 2,
        };
        assert_eq!(origin(&step, "tool_call"), "t1/a1/c2/tool_call");
        assert_eq!(answer_origin(1, 3), "t1/a3/answer");
        assert_eq!(end_origin(2), "t2/turn_ended");
        assert_eq!(message_origin("m-1"), "message/m-1");
        assert!(!"t10/a1/1".starts_with(&turn_prefix(1)));
    }
}
