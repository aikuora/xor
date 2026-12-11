//! Sample crate that unwraps outside tests.

/// Parses the default port.
#[must_use]
pub fn default_port() -> u16 {
    "443".parse().unwrap()
}
