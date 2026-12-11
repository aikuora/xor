//! Sample crate with a suppression and no reason.

/// Maps a code to its group.
// #lizard forgives
#[must_use]
pub fn group(code: u8) -> u8 {
    code / 2
}
