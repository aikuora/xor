//! What the session needs: a keychain that keeps each platform's operator credential, the choice of
//! the platform later commands use, and a way to ask for the operator credential.

use super::domain::Address;

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

/// The system's keychain, which holds only secrets: each platform's operator credential.
pub trait Keychain {
    /// The credential kept for a platform, if any.
    fn credential(&self, address: &Address) -> Result<Option<String>, PortError>;

    fn keep(&self, address: &Address, credential: &str) -> Result<(), PortError>;

    /// Removes the credential kept for a platform; whether there was one.
    fn forget(&self, address: &Address) -> Result<bool, PortError>;
}

/// The platform later commands use, kept apart from the keychain since its address is no secret.
pub trait Choice {
    fn current(&self) -> Result<Option<String>, PortError>;

    fn choose(&self, address: &str) -> Result<(), PortError>;
}

/// Asks for the operator credential of a platform.
pub trait Prompt {
    fn credential(&self, address: &str) -> Result<String, PortError>;
}
