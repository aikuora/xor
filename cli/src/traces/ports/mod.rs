//! What reading traces needs: the operation API, and the files of the project's folder, which name
//! the project.

use super::domain::{SessionId, SessionTrace, Sessions};
use crate::platform::PlatformError;
use crate::session::Session;

/// The operation API, reached with the operator credential.
pub trait Operation {
    /// The project's newest sessions, newest first, at most `limit` or the platform's default.
    async fn sessions(
        &self,
        session: &Session,
        project: &str,
        limit: Option<u8>,
    ) -> Result<Sessions, PlatformError>;

    async fn trace(
        &self,
        session: &Session,
        project: &str,
        id: &SessionId,
    ) -> Result<SessionTrace, PlatformError>;
}
