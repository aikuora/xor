//! Deploys' use cases: uploading a version, reading how it went, handing out its build, and keeping
//! the build's verdict.

use crate::database::StoreError;
use crate::ids::{ProjectId, VersionId};

use super::domain::{BUNDLE_MAX_BYTES, Change, VersionState, changes, parse};
use super::ports::{Build, DeployAccess, DeploysStore, Finished};

#[derive(Debug, thiserror::Error)]
pub enum DeployError {
    #[error("no valid deploy credential for this project")]
    Unauthorized,
    #[error("no such version")]
    NotFound,
    #[error("the bundle is larger than {BUNDLE_MAX_BYTES} bytes")]
    TooLarge,
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, thiserror::Error)]
pub enum FinishError {
    #[error("the version is not building")]
    NotBuilding,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// A version as the deploy API answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionView {
    pub number: u32,
    pub state: VersionState,
    pub refusal: Option<String>,
    pub changes: Vec<Change>,
    pub project_admins: u32,
}

async fn allowed(
    access: &impl DeployAccess,
    project: &ProjectId,
    secret: &str,
) -> Result<(), DeployError> {
    if access.allowed(project, secret).await? {
        Ok(())
    } else {
        Err(DeployError::Unauthorized)
    }
}

/// Adds a version of `project` from its bundle, for the bearer of a deploy credential of that
/// project; its number.
pub async fn upload(
    store: &impl DeploysStore,
    access: &impl DeployAccess,
    project: &ProjectId,
    secret: &str,
    bundle: &str,
) -> Result<u32, DeployError> {
    allowed(access, project, secret).await?;
    if bundle.len() > BUNDLE_MAX_BYTES {
        return Err(DeployError::TooLarge);
    }
    Ok(store.add_version(project, bundle).await?)
}

/// Version `number` of `project`, with how many project admins the project has.
pub async fn read_version(
    store: &impl DeploysStore,
    access: &impl DeployAccess,
    project: &ProjectId,
    secret: &str,
    number: u32,
) -> Result<VersionView, DeployError> {
    allowed(access, project, secret).await?;
    let stored = store
        .version(project, number)
        .await?
        .ok_or(DeployError::NotFound)?;
    Ok(VersionView {
        number,
        state: stored.state,
        refusal: stored.refusal,
        changes: stored.changes,
        project_admins: access.project_admins(project).await?,
    })
}

/// The oldest version of `project` still building.
pub async fn next_build(
    store: &impl DeploysStore,
    project: &ProjectId,
) -> Result<Option<Build>, StoreError> {
    store.next_build(project).await
}

/// Keeps how `version`'s build ended: the manifest `sandbox` read, which is refused unless it
/// follows the project format, or why the build refused it. A kept manifest is compared with the
/// project's previous active version for the changes that wait.
pub async fn finish_build(
    store: &impl DeploysStore,
    project: &ProjectId,
    version: &VersionId,
    reported: Result<String, String>,
) -> Result<(), FinishError> {
    let previous = store
        .previous_manifest(project, version)
        .await?
        .ok_or(FinishError::NotBuilding)?;
    let finished = match reported.and_then(|text| parse(&text).map(|manifest| (text, manifest))) {
        Err(reason) => Finished::Refused(reason),
        Ok((text, manifest)) => {
            // A kept manifest followed the format when it was kept.
            let previous = previous.and_then(|text| parse(&text).ok());
            Finished::Active {
                changes: changes(previous.as_ref(), &manifest),
                manifest: text,
            }
        }
    };
    if store.finish(project, version, &finished).await? {
        Ok(())
    } else {
        Err(FinishError::NotBuilding)
    }
}

/// The projects with work waiting, so `sandbox` starts a process for each.
pub async fn projects_with_work(store: &impl DeploysStore) -> Result<Vec<ProjectId>, StoreError> {
    store.projects_with_work().await
}
