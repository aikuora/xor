//! Sample crate with a suppression and no reason.

/// Parses the default port.
#[expect(clippy::unwrap_used)]
#[must_use]
pub fn default_port() -> u16 {
    "443".parse().unwrap()
}
