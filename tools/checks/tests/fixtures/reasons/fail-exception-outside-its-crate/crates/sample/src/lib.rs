//! Sample crate whose every suppression carries its reason.
#![expect(clippy::module_name_repetitions, reason = "names repeat on purpose")]
#![allow(dead_code, reason = "an unused item is kept on purpose")]

/// Parses the default port.
#[expect(clippy::unwrap_used, reason = "the literal always parses")]
#[must_use]
pub fn default_port() -> u16 {
    "443".parse().unwrap()
}

/// Keeps the lowest byte of a value.
#[allow(clippy::cast_possible_truncation, reason = "the low byte")]
#[must_use]
pub fn low_byte(value: u32) -> u8 {
    value as u8
}

// jscpd:ignore-start -- a lookup table kept verbatim from its specification
/// The lookup table.
pub const TABLE: [u8; 4] = [1, 2, 3, 4];
// jscpd:ignore-end

/// Maps a code to its group.
// #lizard forgives -- a flat dispatch table reads best as one function
#[must_use]
pub fn group(code: u8) -> u8 {
    code / 2
}

/// A placeholder shown in documentation.
pub const PLACEHOLDER: &str = "change-me"; // betterleaks:allow -- a documented placeholder

/// Prints a greeting.
#[expect(clippy::print_stdout, reason = "a greeting for the user")]
pub fn greet() {
    println!("hello");
}
