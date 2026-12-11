//! Sample crate with a suppression and no reason.
#![expect(clippy::module_name_repetitions)]

/// Returns the answer.
#[must_use]
pub fn answer() -> u32 {
    42
}
