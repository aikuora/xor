//! A model call: the request `conductor` sends and its checks, its fingerprint, the provider's
//! key, what a provider says as it answers, and the lines that answer is told in, the key struck
//! from each.

mod asked;
mod fingerprint;
mod lines;

use std::fmt;

pub use asked::{MAX_MODEL_CALL_BYTES, parse};
pub use fingerprint::fingerprint;
pub use lines::Lines;
pub use protocol::{
    Choice, FailureCode, Finish, ModelCall, ModelCallRequest, ModelFailure, ModelLine,
    ModelProvider, ProviderKind, Usage,
};
use serde_json::Value;

/// A model provider's key, which never shows itself in a debug form.
#[derive(Clone, PartialEq, Eq)]
pub struct Key(String);

impl Key {
    /// A key is never empty, so striking it always means something.
    pub fn new(key: String) -> Option<Self> {
        (!key.is_empty()).then_some(Self(key))
    }

    /// The key itself, for the one header that carries it to the provider.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Key(hidden)")
    }
}

/// What a provider said as it answered: a piece of the answer's text, or a tool the model chose,
/// whole. Its reasoning is never told, so it is no part of this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Text(String),
    Choice(Choice),
}

/// How a provider's answer ended: what it needs back of the answer, why it ended, and what it
/// consumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ended {
    pub replay: Value,
    pub finish: Finish,
    pub usage: Usage,
}

/// A failure with no wait to tell.
#[must_use]
pub fn failure(code: FailureCode) -> ModelFailure {
    ModelFailure {
        code,
        retry_after: None,
    }
}
