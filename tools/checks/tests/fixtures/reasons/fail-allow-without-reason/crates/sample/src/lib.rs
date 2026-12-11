//! Sample crate with a suppression and no reason.

/// Keeps the lowest byte of a value.
#[allow(clippy::cast_possible_truncation)]
#[must_use]
pub fn low_byte(value: u32) -> u8 {
    value as u8
}
