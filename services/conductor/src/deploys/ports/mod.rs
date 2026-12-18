//! What deploys needs from outside: where versions are kept, and tenancy's answer on who may
//! deploy a project.

use std::future::Future;

use crate::database::StoreError;
use crate::ids::{ProjectId, VersionId};

use super::domain::{Change, VersionState};

/// A version as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredVersion {
    pub state: VersionState,
    pub refusal: Option<String>,
    pub changes: Vec<Change>,
}

/// A version to build: its id and its bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    pub version: VersionId,
    pub bundle: String,
}

/// How a build ended, as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Finished {
    /// The manifest, as the component answered it, and the changes it makes that wait.
    Active {
        manifest: String,
        changes: Vec<Change>,
    },
    Refused(String),
}

pub trait DeploysStore: Sync {
    /// Adds a version of `project` that starts building; its number, one past the last.
    fn add_version(
        &self,
        project: &ProjectId,
        bundle: &str,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn version(
        &self,
        project: &ProjectId,
        number: u32,
    ) -> impl Future<Output = Result<Option<StoredVersion>, StoreError>> + Send;

    /// The oldest version still building; asking changes nothing.
    fn next_build(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<Build>, StoreError>> + Send;

    /// When `version` is building, the manifest of the project's newest active version before
    /// it, if any; `None` when `version` is not building.
    fn previous_manifest(
        &self,
        project: &ProjectId,
        version: &VersionId,
    ) -> impl Future<Output = Result<Option<Option<String>>, StoreError>> + Send;

    /// Ends a building version's build; false when it was no longer building.
    fn finish(
        &self,
        project: &ProjectId,
        version: &VersionId,
        finished: &Finished,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// The projects with a queued run or a building version, across every project.
    fn projects_with_work(&self)
    -> impl Future<Output = Result<Vec<ProjectId>, StoreError>> + Send;
}

/// Tenancy's answers on a project's deploy credentials and project admins.
pub trait DeployAccess: Sync {
    fn allowed(
        &self,
        project: &ProjectId,
        secret: &str,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn project_admins(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;
}
