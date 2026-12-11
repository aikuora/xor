//! Sample crate that suppresses without a reason.

/// Returns the answer.
#[expect(clippy::must_use_candidate)]
pub fn answer() -> u32 {
    42
}
