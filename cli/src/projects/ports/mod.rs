//! What projects need: the operation API, the files of a project's folder, a way to read each
//! provider's client secret, and a sealer that seals it so only the platform's credential store
//! opens it.

use std::path::Path;

use protocol::Sealed;

use super::domain::{ClientSecret, NewProject};
use crate::platform::PlatformError;
use crate::session::Session;

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PortError(pub String);

/// A project the platform just made: its id and its invitation's path below the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    pub id: String,
    pub invitation: String,
}

/// What sealing one provider's client secret takes: the project's public key, its id, and the
/// ticket for that one secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sealing {
    pub key: String,
    /// The X25519 public key, unpadded base64url.
    pub public_key: String,
    pub ticket: String,
}

/// The operation API, reached with the operator credential.
pub trait Operation {
    async fn create_project(
        &self,
        session: &Session,
        project: &NewProject,
    ) -> Result<Created, PlatformError>;

    /// The key and a ticket to seal the client secret of `project`'s provider `issuer`.
    async fn sealing(
        &self,
        session: &Session,
        project: &str,
        issuer: &str,
    ) -> Result<Sealing, PlatformError>;

    /// Stores the sealed client secret of `project`'s provider `issuer`, once.
    async fn store_client_secret(
        &self,
        session: &Session,
        project: &str,
        issuer: &str,
        sealed: &Sealed,
    ) -> Result<(), PlatformError>;
}

/// Text files, such as a project's file and its bundle.
pub trait Files {
    /// The file's text, or `None` when it does not exist.
    fn read(&self, path: &Path) -> Result<Option<String>, PortError>;

    /// Writes the file, making its folders.
    fn write(&self, path: &Path, text: &str) -> Result<(), PortError>;
}

/// Asks for the client secret of each provider, in the order the providers were given.
pub trait Secrets {
    fn client_secret(&self, issuer: &str) -> Result<String, PortError>;
}

/// Seals a client secret for the project's key with the sealed format's `info`, so only the
/// platform's credential store opens it, and only as that provider's secret of that project.
pub trait Sealer {
    fn seal(
        &self,
        sealing: &Sealing,
        info: &[u8],
        secret: &ClientSecret,
    ) -> Result<Sealed, PortError>;
}
