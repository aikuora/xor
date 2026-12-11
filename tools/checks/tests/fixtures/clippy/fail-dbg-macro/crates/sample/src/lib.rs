//! Sample crate that leaves a debugging macro.

/// Doubles a value.
#[must_use]
pub fn double(value: u32) -> u32 {
    dbg!(value * 2)
}
