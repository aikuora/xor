//! A session's model steps as the record keeps them, which the agent loop reads to go on from
//! where a turn stopped and the trace reads without content.

use protocol::ModelProvider;

/// How a model step stands in the record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeptOutcome {
    /// Recorded before it left, with no outcome yet.
    Open,
    /// Answered: its content, `{text, choices, replay}`, unless a privacy erasure removed it, and
    /// why the answer ended.
    Answered {
        content: Option<String>,
        finish: String,
    },
    /// Failed, with the code its provider or `egress` named.
    Failed { code: String },
    /// It outlived the time `egress` may take on it without an outcome.
    Uncertain,
    /// The record refused it before it left, naming why; it never left.
    Refused { reason: String },
}

/// A model step of a session: its session step, the agent, provider and model it asked, when it
/// was recorded and whether that is longer ago than `egress` may still take on it, how it stands,
/// how long it took to its outcome, and its outcome's entry, whose usage metering keeps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptStep {
    pub step: String,
    pub agent: String,
    pub provider: ModelProvider,
    pub model: String,
    pub recorded_at: String,
    pub old: bool,
    pub outcome: KeptOutcome,
    pub took_ms: Option<i64>,
    pub outcome_entry: Option<i64>,
}
