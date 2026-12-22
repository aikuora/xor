//! Reading traces: the project's id, then the operation API's answer.

use std::path::Path;

use super::domain::{SessionId, SessionTrace, Sessions};
use super::ports::Operation;
use crate::platform::PlatformError;
use crate::projects::{Files, ProjectsError, project_id};
use crate::session::Session;

/// The ports reading traces needs, apart so each use case takes them as one.
pub struct Ports<O, F> {
    pub operation: O,
    pub files: F,
}

/// Whose sessions to read: the platform signed in to, and the project, chosen with `--project` or
/// named by the folder's project file.
pub struct Target<'a> {
    pub folder: &'a Path,
    pub session: &'a Session,
    pub project: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TracesError {
    #[error(transparent)]
    Projects(#[from] ProjectsError),
    #[error(transparent)]
    Platform(#[from] PlatformError),
}

fn project<F: Files>(files: &F, target: &Target<'_>) -> Result<String, ProjectsError> {
    project_id(
        files,
        target.folder,
        &target.session.address,
        target.project,
    )
}

/// The project's id and its newest sessions, at most `limit`.
pub async fn sessions<O: Operation, F: Files>(
    ports: &Ports<O, F>,
    target: &Target<'_>,
    limit: Option<u8>,
) -> Result<(String, Sessions), TracesError> {
    let project = project(&ports.files, target)?;
    let sessions = ports
        .operation
        .sessions(target.session, &project, limit)
        .await?;
    Ok((project, sessions))
}

/// The trace of the project's session `id`.
pub async fn trace<O: Operation, F: Files>(
    ports: &Ports<O, F>,
    target: &Target<'_>,
    id: &SessionId,
) -> Result<SessionTrace, TracesError> {
    let project = project(&ports.files, target)?;
    Ok(ports.operation.trace(target.session, &project, id).await?)
}

#[cfg(test)]
mod tests;
