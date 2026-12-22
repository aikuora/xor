//! A project's agent sessions and a session's trace as the operation API answers them, and the
//! text the builder reads: what each step was, how it went and what it cost, never its content.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde::Deserialize;

/// The most sessions the operation API answers at once.
pub const MOST_SESSIONS: u8 = 100;

/// The token kinds in the order a step's line shows them; a kind this version of `xor` does not
/// know follows them.
const TOKEN_KINDS: [&str; 5] = ["input", "output", "cache_read", "cache_write", "reasoning"];

/// Why a session id was refused before anything was asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a session's id, a UUID such as 2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f")]
pub struct NotASession(pub String);

/// A session's id, a UUID, so it can name a path of the operation API.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionId(String);

impl SessionId {
    pub fn parse(text: &str) -> Result<Self, NotASession> {
        const HYPHENS: [usize; 4] = [8, 13, 18, 23];
        let uuid = text.len() == 36
            && text.char_indices().all(|(at, character)| {
                if HYPHENS.contains(&at) {
                    character == '-'
                } else {
                    character.is_ascii_hexdigit()
                }
            });
        if uuid {
            Ok(Self(text.to_ascii_lowercase()))
        } else {
            Err(NotASession(text.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The operation API's `SessionSummary`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SessionSummary {
    pub id: String,
    pub agent: String,
    pub state: String,
    pub created_at: String,
}

/// The operation API's `Sessions`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Sessions {
    pub sessions: Vec<SessionSummary>,
}

/// The operation API's `TraceProvider`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TraceProvider {
    pub name: String,
    pub kind: String,
}

/// The operation API's `TraceStep`: a model step or a tool call, without its content.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TraceStep {
    pub session_step: String,
    pub kind: String,
    pub state: String,
    pub start: String,
    pub duration_ms: Option<i64>,
    pub provider: Option<TraceProvider>,
    pub model: Option<String>,
    pub tokens: Option<BTreeMap<String, i64>>,
    pub finish: Option<String>,
    pub tool: Option<String>,
    pub run_state: Option<String>,
    pub error_code: Option<String>,
}

/// The operation API's `TurnTrace`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct TurnTrace {
    pub turn: u32,
    pub steps: Vec<TraceStep>,
}

/// The operation API's `SessionTrace`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SessionTrace {
    pub session: SessionSummary,
    pub turns: Vec<TurnTrace>,
}

/// What `xor sessions` prints: one line per session, newest first, its columns aligned.
pub fn listed(project: &str, sessions: &[SessionSummary]) -> String {
    if sessions.is_empty() {
        return format!("Project {project} has no session yet.\n");
    }
    let rows: Vec<[&str; 4]> = sessions
        .iter()
        .map(|each| {
            [
                each.id.as_str(),
                each.agent.as_str(),
                each.state.as_str(),
                each.created_at.as_str(),
            ]
        })
        .collect();
    let header = ["SESSION", "AGENT", "STATE", "OPENED"];
    let widths: Vec<usize> = (0..header.len())
        .map(|column| {
            rows.iter()
                .chain([&header])
                .map(|row| row[column].chars().count())
                .max()
                .unwrap_or_default()
        })
        .collect();
    let mut text = String::new();
    for row in [&header].into_iter().chain(&rows) {
        let mut line = String::new();
        for (cell, width) in row.iter().zip(&widths) {
            let _ = write!(line, "{cell:<width$}  ");
        }
        let _ = writeln!(text, "{}", line.trim_end());
    }
    text
}

/// A step's tokens, by kind in `TOKEN_KINDS`' order, then any other kind.
fn tokens(counted: &BTreeMap<String, i64>) -> String {
    if counted.is_empty() {
        return "no tokens".to_owned();
    }
    let known = TOKEN_KINDS
        .iter()
        .filter_map(|kind| counted.get_key_value(*kind));
    let others = counted
        .iter()
        .filter(|(kind, _)| !TOKEN_KINDS.contains(&kind.as_str()));
    let each: Vec<String> = known
        .chain(others)
        .map(|(kind, count)| format!("{kind} {count}"))
        .collect();
    format!("tokens {}", each.join(", "))
}

/// One step's line: its session step, kind, state and timing, then what it asked or ran.
fn step_line(step: &TraceStep) -> String {
    let duration = step
        .duration_ms
        .map_or_else(|| "not ended".to_owned(), |ms| format!("{ms} ms"));
    let mut parts = vec![format!(
        "{} {} {}, started {}, {duration}",
        step.session_step, step.kind, step.state, step.start
    )];
    if let Some(provider) = &step.provider {
        parts.push(format!("provider {} ({})", provider.name, provider.kind));
    }
    if let Some(model) = &step.model {
        parts.push(format!("model {model}"));
    }
    if let Some(counted) = &step.tokens {
        parts.push(tokens(counted));
    }
    let named = [
        ("finish", &step.finish),
        ("tool", &step.tool),
        ("run", &step.run_state),
        ("error", &step.error_code),
    ];
    for (label, value) in named {
        if let Some(value) = value {
            parts.push(format!("{label} {value}"));
        }
    }
    parts.join("; ")
}

/// What `xor trace` prints: the session, then each turn's steps in the order the turn took them.
pub fn traced(trace: &SessionTrace) -> String {
    let session = &trace.session;
    let mut text = format!(
        "Session {} with the agent {}, {}, opened {}.\n",
        session.id, session.agent, session.state, session.created_at
    );
    if trace.turns.is_empty() {
        text.push_str("No turn yet.\n");
    }
    for turn in &trace.turns {
        let _ = writeln!(text, "Turn {}:", turn.turn);
        if turn.steps.is_empty() {
            text.push_str("  no step yet\n");
        }
        for step in &turn.steps {
            let _ = writeln!(text, "  {}", step_line(step));
        }
    }
    text
}

#[cfg(test)]
mod tests;
