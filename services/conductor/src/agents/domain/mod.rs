//! The agent loop's rules, without I/O: where a session stands, its durable events, its session
//! steps, what the model reads, what to do next for an answer, what a tool gives back, and the
//! limits of a turn.

mod attempts;
mod context;
mod events;
mod steps;
mod tools;

pub use attempts::{
    Answer, Attempt, INPUT_TOO_LONG, Kept as KeptAttempt, MAX_ATTEMPTS, Next, Seen, next,
};
pub use context::{Done, conversation};
pub use events::{Event, Kept, Stop};
pub use steps::{
    ModelStep, ToolStep, answer_origin, end_origin, message_origin, origin, turn_prefix,
};
pub use tools::{Ran, runnable};

use protocol::{ModelProvider, Reasoning, Tool};

/// The most answers of the model in one turn: a turn that would need another ends.
pub const MAX_ANSWERS: u32 = 16;
/// The most tools one answer may choose: an answer that chooses more ends the turn before any runs.
pub const MAX_CHOICES: usize = 16;
/// The longest a turn may take, in seconds, not counting its waits for runs.
pub const TURN_SECONDS: u64 = 15 * 60;
/// The most times a turn is taken up while its lease ran out each time before: the next take-up
/// ends it.
pub const TAKEN_AT_MOST: u32 = 3;
/// How long a turn stays its replica's without being renewed, in seconds.
pub const LEASE_SECONDS: u32 = 30;
/// How often a replica renews each turn it holds, and looks for turns queued or abandoned, in
/// seconds: a third of the lease, so a lease is never lost to a late renewal alone.
pub const RENEW_SECONDS: u64 = 10;
/// The longest message, in bytes.
pub const MESSAGE_MAX_BYTES: usize = 32 * 1024;

/// Where a session stands: between turns, in a turn, or in a turn that waits for a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    Idle,
    Working,
    Waiting,
}

impl SessionState {
    pub const ALL: [Self; 3] = [Self::Idle, Self::Working, Self::Waiting];

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == text)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Working => "working",
            Self::Waiting => "waiting",
        }
    }
}

/// An agent of the newest version, as a turn asks it: its instructions, the provider and model it
/// runs on, how much the model reasons and the most it writes per call, and the tools it offers.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentSpec {
    pub instructions: String,
    pub provider: ModelProvider,
    pub model: String,
    pub reasoning: Option<Reasoning>,
    pub output: u32,
    pub tools: Vec<Tool>,
}

/// The most bytes of text one live piece carries, since a `NOTIFY` payload holds at most 8,000.
pub const PIECE_MAX_BYTES: usize = 4 * 1024;

/// `text` in pieces of at most `PIECE_MAX_BYTES`, each cut between two characters.
pub fn pieces(text: &str) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let mut end = rest.len().min(PIECE_MAX_BYTES);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let (piece, after) = rest.split_at(end);
        pieces.push(piece);
        rest = after;
    }
    pieces
}

/// Whether a message's text may be kept: at most 32 KiB, and no NUL, which nothing keeps.
pub fn is_message(text: &str) -> bool {
    text.len() <= MESSAGE_MAX_BYTES && !text.contains('\0')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_reads_back() {
        for state in SessionState::ALL {
            assert_eq!(SessionState::parse(state.as_str()), Some(state));
        }
        assert_eq!(SessionState::parse("busy"), None);
    }

    #[test]
    fn live_text_goes_in_pieces_of_at_most_4_kib_cut_between_characters() {
        assert_eq!(pieces("hello"), ["hello"]);
        assert_eq!(pieces(""), Vec::<&str>::new());
        let text = format!("{}é{}", "a".repeat(PIECE_MAX_BYTES - 1), "b".repeat(10));
        let cut = pieces(&text);
        assert_eq!(cut.len(), 2);
        assert_eq!(cut[0].len(), PIECE_MAX_BYTES - 1);
        assert_eq!(cut.concat(), text);
    }

    #[test]
    fn a_message_is_at_most_32_kib_without_nul() {
        assert!(is_message(&"a".repeat(MESSAGE_MAX_BYTES)));
        assert!(!is_message(&"a".repeat(MESSAGE_MAX_BYTES + 1)));
        assert!(!is_message("a\0b"));
    }
}
