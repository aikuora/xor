//! A deploy: the project's id, pnpm's install and build, a deploy credential, the upload, and
//! waiting until the platform built or refused the version.

use std::path::Path;

use super::domain::{BUNDLE, BUNDLE_MAX_BYTES, State, Version};
use super::ports::{BuildFailure, Builder, Pause, Platform};
use crate::platform::PlatformError;
use crate::projects::{Files, PortError, ProjectsError, project_id};
use crate::session::Session;

/// How many times a deploy asks whether its version was built, with a pause between each.
pub const POLLS: u32 = 600;

/// The ports a deploy needs, apart so the use case takes them as one.
pub struct Ports<B, P, F, S> {
    pub builder: B,
    pub platform: P,
    pub files: F,
    pub pause: S,
}

/// What to deploy, where, and which project it becomes a version of.
pub struct Target<'a> {
    pub folder: &'a Path,
    pub session: &'a Session,
    /// The project chosen with `--project`, instead of the folder's project file's.
    pub project: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DeployError {
    #[error(
        "{0} holds no package.json: run xor deploy in the folder that holds xor/, or give the project's folder"
    )]
    NotAProject(String),
    #[error(
        "pnpm is not installed: xor deploy builds the project with pnpm (https://pnpm.io/installation)"
    )]
    NoPnpm,
    #[error(
        "pnpm install failed ({0}): pnpm refuses a Node or pnpm outside the versions package.json's engines and packageManager declare; its output is above"
    )]
    Install(BuildFailure),
    #[error("the build failed ({0}); its output is above")]
    Build(BuildFailure),
    #[error(
        "the build wrote no {0}: the project's vite.config.ts must be `export {{ default }} from \"@aikuora/xor/vite\";`"
    )]
    NoBundle(String),
    #[error("the bundle has {0} bytes; the platform takes at most 8 MiB")]
    TooLarge(usize),
    #[error(transparent)]
    Projects(#[from] ProjectsError),
    #[error("{0}")]
    Files(#[from] PortError),
    #[error(transparent)]
    Platform(#[from] PlatformError),
    #[error("version {0} is still building; run xor deploy again later to see its answer")]
    StillBuilding(u32),
}

/// Deploys the folder's project to the session's platform; the version once built or refused.
pub async fn deploy<B: Builder, P: Platform, F: Files, S: Pause>(
    ports: &Ports<B, P, F, S>,
    target: &Target<'_>,
) -> Result<Version, DeployError> {
    let folder = target.folder;
    if ports.files.read(&folder.join("package.json"))?.is_none() {
        return Err(DeployError::NotAProject(folder.display().to_string()));
    }
    let project = project_id(
        &ports.files,
        folder,
        &target.session.address,
        target.project,
    )?;
    let bundle = bundle(ports, folder).await?;
    let credential = ports
        .platform
        .deploy_credential(target.session, &project)
        .await?;
    let number = ports.platform.upload(&credential, &project, bundle).await?;
    for _ in 0..POLLS {
        let version = ports
            .platform
            .version(&credential, &project, number)
            .await?;
        if version.state != State::Building {
            return Ok(version);
        }
        ports.pause.pause().await;
    }
    Err(DeployError::StillBuilding(number))
}

/// Installs and builds the project with pnpm; the bundle the build wrote.
async fn bundle<B: Builder, P, F: Files, S>(
    ports: &Ports<B, P, F, S>,
    folder: &Path,
) -> Result<String, DeployError> {
    if !ports.builder.available().await {
        return Err(DeployError::NoPnpm);
    }
    ports
        .builder
        .install(folder)
        .await
        .map_err(DeployError::Install)?;
    ports
        .builder
        .build(folder)
        .await
        .map_err(DeployError::Build)?;
    let path = folder.join(BUNDLE);
    let bundle = ports
        .files
        .read(&path)?
        .ok_or_else(|| DeployError::NoBundle(path.display().to_string()))?;
    if bundle.len() > BUNDLE_MAX_BYTES {
        return Err(DeployError::TooLarge(bundle.len()));
    }
    Ok(bundle)
}

#[cfg(test)]
mod tests;
