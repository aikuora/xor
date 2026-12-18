//! Creating a project, sealing and storing each provider's client secret, remembering the project's
//! id, and finding the id a deploy uses.

mod secrets;

use std::path::{Path, PathBuf};

use super::domain::{NewProject, PROJECT_FILE, ProjectFile, Refusal, is_project_id};
use super::ports::{Files, Operation, PortError, Sealer, Secrets};
use crate::platform::PlatformError;
use crate::session::{Address, Session};

/// The ports creating a project needs, apart so the use case takes them as one.
pub struct Ports<O, F, S, Z> {
    pub operation: O,
    pub files: F,
    pub secrets: S,
    pub sealer: Z,
}

/// A project made and remembered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    pub id: String,
    /// Where its first project admin accepts the invitation.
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
    #[error("the client secret of {issuer} could not be read: {reason}")]
    Secret { issuer: String, reason: String },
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
    #[error(
        "project {id} was created, but {}; no one signs in through such a provider. Its invitation, shown only now: {invitation}",
        secrets::not_stored(.failures)
    )]
    NotStored {
        id: String,
        invitation: String,
        /// Each provider whose client secret was not stored, and why.
        failures: Vec<(String, String)>,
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

/// Creates the project on the session's platform with each provider's client secret, read first,
/// sealed and stored, and writes its id for that platform into the folder's project file, keeping
/// the ids of other platforms.
pub async fn create(
    ports: &Ports<impl Operation, impl Files, impl Secrets, impl Sealer>,
    session: &Session,
    project: &NewProject,
    folder: &Path,
) -> Result<Made, ProjectsError> {
    let (path, mut held) = project_file(&ports.files, folder)?;
    let secrets = secrets::read(&ports.secrets, project)?;
    let created = ports.operation.create_project(session, project).await?;
    if !is_project_id(&created.id) {
        return Err(Refusal::ProjectId(created.id).into());
    }
    let page = format!("/console/{}/invitations/", created.id.to_ascii_lowercase());
    if !created.invitation.starts_with(&page) {
        return Err(ProjectsError::Invitation(created.invitation));
    }
    let invitation = format!("{}{}", session.address, created.invitation);
    let id = created.id.to_ascii_lowercase();
    let failures = secrets::store(ports, session, &id, secrets).await;
    held.projects
        .insert(session.address.as_str().to_owned(), id.clone());
    let written = ports.files.write(&path, &held.text());
    if !failures.is_empty() {
        return Err(ProjectsError::NotStored {
            id,
            invitation,
            failures,
        });
    }
    if let Err(error) = written {
        return Err(ProjectsError::NotWritten {
            id,
            invitation,
            file: path.display().to_string(),
            reason: error.0,
        });
    }
    Ok(Made {
        id,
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
