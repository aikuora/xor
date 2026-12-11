//! Sample crate that suppresses with allow instead of expect.

/// Returns the answer.
#[allow(clippy::must_use_candidate, reason = "callers may ignore the answer")]
pub fn answer() -> u32 {
    42
}
