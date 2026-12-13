//! Creating a project and remembering its id, and finding the id a deploy uses.

use std::path::{Path, PathBuf};

use super::domain::{NewProject, PROJECT_FILE, ProjectFile, Refusal, is_project_id};
use super::ports::{Files, Operation, PortError};
use crate::platform::PlatformError;
use crate::session::{Address, Session};

/// A project made and remembered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub id: String,
    /// Where its first tenant admin accepts the invitation.
    pub invitation: String,
    pub file: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProjectsError {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error(transparent)]
    Platform(#[from] PlatformError),
    #[error("{0}")]
    Files(#[from] PortError),
    #[error("the platform answered an invitation that is not one: `{0}`")]
    Invitation(String),
    #[error(
        "project {id} was created, but {file} could not be written ({reason}); its invitation, shown only now: {invitation}"
    )]
    NotWritten {
        id: String,
        invitation: String,
        file: String,
        reason: String,
    },
    #[error("{file} names no project on {address}: run `xor projects create`, or pass `--project`")]
    NoProject { file: String, address: Address },
}

/// The project file of a folder and what it holds, an empty one when it does not exist.
fn project_file(
    files: &impl Files,
    folder: &Path,
) -> Result<(PathBuf, ProjectFile), ProjectsError> {
    let path = folder.join(PROJECT_FILE);
    let held = match files.read(&path)? {
        Some(text) => ProjectFile::read(&path.display().to_string(), &text)?,
        None => ProjectFile::default(),
    };
    Ok((path, held))
}

/// Creates the project on the session's platform and writes its id for that platform into the
/// folder's project file, keeping the ids of other platforms.
pub async fn create(
    operation: &impl Operation,
    files: &impl Files,
    session: &Session,
    project: &NewProject,
    folder: &Path,
) -> Result<Made, ProjectsError> {
    let (path, mut held) = project_file(files, folder)?;
    let created = operation.create_project(session, project).await?;
    if !is_project_id(&created.id) {
        return Err(Refusal::ProjectId(created.id).into());
    }
    if !created.invitation.starts_with("/invitations/") {
        return Err(ProjectsError::Invitation(created.invitation));
    }
    let invitation = format!("{}{}", session.address, created.invitation);
    held.projects
        .insert(session.address.as_str().to_owned(), created.id.clone());
    if let Err(error) = files.write(&path, &held.text()) {
        return Err(ProjectsError::NotWritten {
            id: created.id,
            invitation,
            file: path.display().to_string(),
            reason: error.0,
        });
    }
    Ok(Made {
        id: created.id,
        invitation,
        file: path,
    })
}

/// The project a deploy to `address` uses: `chosen` when given, else the folder's project file's.
pub fn project_id(
    files: &impl Files,
    folder: &Path,
    address: &Address,
    chosen: Option<&str>,
) -> Result<String, ProjectsError> {
    if let Some(id) = chosen {
        return if is_project_id(id) {
            Ok(id.to_ascii_lowercase())
        } else {
            Err(Refusal::ProjectId(id.to_owned()).into())
        };
    }
    let (path, held) = project_file(files, folder)?;
    held.id(address.as_str())?
        .ok_or_else(|| ProjectsError::NoProject {
            file: path.display().to_string(),
            address: address.clone(),
        })
}

#[cfg(test)]
mod tests;
