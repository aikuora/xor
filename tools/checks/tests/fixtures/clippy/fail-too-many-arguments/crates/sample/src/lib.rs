//! Sample crate with a function of six parameters.

/// Adds six amounts.
#[must_use]
pub fn total(first: u32, second: u32, third: u32, fourth: u32, fifth: u32, sixth: u32) -> u32 {
    first + second + third + fourth + fifth + sixth
}
