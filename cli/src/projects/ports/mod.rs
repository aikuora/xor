//! What projects need: the operation API, and the files of a project's folder.

use std::path::Path;

use super::domain::NewProject;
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

/// The operation API, reached with the operator credential.
pub trait Operation {
    async fn create_project(
        &self,
        session: &Session,
        project: &NewProject,
    ) -> Result<Created, PlatformError>;
}

/// Text files, such as a project's file and its bundle.
pub trait Files {
    /// The file's text, or `None` when it does not exist.
    fn read(&self, path: &Path) -> Result<Option<String>, PortError>;

    /// Writes the file, making its folders.
    fn write(&self, path: &Path, text: &str) -> Result<(), PortError>;
}
