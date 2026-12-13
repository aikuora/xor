//! What the session needs: a keychain that keeps credentials per platform and the current
//! platform, and a way to ask for the operator credential.

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

/// The system's keychain, as the command line uses it.
pub trait Keychain {
    /// The credential kept for a platform's address, if any.
    fn credential(&self, address: &str) -> Result<Option<String>, PortError>;

    fn keep(&self, address: &str, credential: &str) -> Result<(), PortError>;

    /// The address of the platform later commands use, if one was chosen.
    fn current(&self) -> Result<Option<String>, PortError>;

    fn choose(&self, address: &str) -> Result<(), PortError>;
}

/// Asks for the operator credential of a platform.
pub trait Prompt {
    fn credential(&self, address: &str) -> Result<String, PortError>;
}
