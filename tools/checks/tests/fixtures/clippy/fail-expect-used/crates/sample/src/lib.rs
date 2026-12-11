//! Sample crate that calls expect outside tests.

/// Parses the default port.
#[must_use]
pub fn default_port() -> u16 {
    "443".parse().expect("a valid port")
}
