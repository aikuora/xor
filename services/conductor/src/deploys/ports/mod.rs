//! What deploys needs from outside: where versions and the components their builds kept are kept,
//! the record of each version's deploy and build, tenancy's answer on who may deploy a project and
//! for whom, governance's answer on what its project admins approved and what a version's review
//! needs, and credentials' answer on which model providers' keys are entered.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::governance::{Review, Use};
use crate::ids::{DeployCredentialId, PersonId, ProjectId, VersionId};

use super::domain::{BuildRefusal, Change, ProviderKind, VersionState};

/// Who deploys a version: the deploy credential it is uploaded with, and the person that credential
/// names, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployer {
    pub credential: DeployCredentialId,
    pub person: Option<PersonId>,
}

/// A version as it is kept, with its manifest and the manifest's `sha256()` in lowercase
/// hexadecimal once it is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredVersion {
    pub id: VersionId,
    /// The person who deployed it; `None` for a deploy that named no one.
    pub deployed_by: Option<PersonId>,
    pub state: VersionState,
    pub refusal: Option<String>,
    pub changes: Vec<Change>,
    pub manifest: Option<String>,
    pub hash: Option<String>,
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
    /// The manifest, as the component answered it, the changes it makes that wait, and the
    /// SHA-256 of the component it was read from, in lowercase hexadecimal.
    Active {
        manifest: String,
        changes: Vec<Change>,
        component_sha256: String,
    },
    Refused(String),
}

/// What happened to a version, as the record keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happened {
    /// It was uploaded, and starts building.
    Deployed,
    /// Its build ended, and it is active.
    Built,
    /// Its build ended, and it was refused.
    Refused(BuildRefusal),
}

/// The record of each version's deploy and build.
pub trait Recorder: Sync {
    /// Records, as part of `work`, what `happened` to `version`, with the person who deployed it
    /// when it was deployed, so the entry commits with it.
    fn record_version(
        &self,
        work: &mut Work,
        project: &ProjectId,
        happened: (Happened, &VersionId),
        by: Option<&PersonId>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// What keeping how a build ended did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finishing {
    Kept,
    /// The version was no longer building.
    NotBuilding,
    /// The component kept for the version, if any, does not have the SHA-256 the build reported,
    /// so the version still builds.
    OtherComponent,
}

/// An active version: its id, its number, its manifest's `sha256()` in lowercase hexadecimal, the
/// manifest's text, and the person who deployed it, if its deploy named one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub version: VersionId,
    pub number: u32,
    pub hash: String,
    pub manifest: String,
    pub deployed_by: Option<PersonId>,
}

/// A version as a project admin reads it in the list of versions: its id, number and state, when it
/// was deployed, in RFC 3339 in UTC, why it was refused, and the changes it waited on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub version: VersionId,
    pub number: u32,
    pub state: VersionState,
    pub deployed_at: String,
    pub refusal: Option<String>,
    pub changes: Vec<Change>,
}

pub trait DeploysStore: Sync {
    /// Adds a version of `project` that starts building, deployed by `deployer`, as part of a work
    /// in the project, which its caller commits: the version, and its number, one past the last.
    fn add_version(
        &self,
        project: &ProjectId,
        bundle: &str,
        deployer: &Deployer,
    ) -> impl Future<Output = Result<(Work, (VersionId, u32)), StoreError>> + Send;

    fn version(
        &self,
        project: &ProjectId,
        number: u32,
    ) -> impl Future<Output = Result<Option<StoredVersion>, StoreError>> + Send;

    /// The project's newest versions, newest first, at most `limit` of them.
    fn versions(
        &self,
        project: &ProjectId,
        limit: u32,
    ) -> impl Future<Output = Result<Vec<Listed>, StoreError>> + Send;

    /// The oldest version still building; asking changes nothing.
    fn next_build(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<Build>, StoreError>> + Send;

    /// Whether `version` is building.
    fn building(
        &self,
        project: &ProjectId,
        version: &VersionId,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// The project's newest active version, if any.
    fn newest(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<Kept>, StoreError>> + Send;

    /// The project's newest active version, if any, read as part of `work`.
    fn newest_in(
        &self,
        work: &mut Work,
    ) -> impl Future<Output = Result<Option<Kept>, StoreError>> + Send;

    /// Ends a building version's build, as part of a work in the project, which its caller commits
    /// once it is kept: an active one only if the component kept for it has the SHA-256 the build
    /// reported.
    fn finish(
        &self,
        project: &ProjectId,
        version: &VersionId,
        finished: &Finished,
    ) -> impl Future<Output = Result<(Work, Finishing), StoreError>> + Send;

    /// Stores or replaces the component of a building version; false when it was not building.
    fn keep_component(
        &self,
        project: &ProjectId,
        version: &VersionId,
        component: &[u8],
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// The component kept for `version`, only once it is active.
    fn component(
        &self,
        project: &ProjectId,
        version: &VersionId,
    ) -> impl Future<Output = Result<Option<Vec<u8>>, StoreError>> + Send;

    /// The SHA-256 of the component kept for `version`, in lowercase hexadecimal, if one is, read
    /// as part of `work`.
    fn component_sha256(
        &self,
        work: &mut Work,
        version: &VersionId,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;

    /// The projects with a queued run or a building version, across every project.
    fn projects_with_work(&self)
    -> impl Future<Output = Result<Vec<ProjectId>, StoreError>> + Send;
}

/// Tenancy's answers on a project's deploy credentials and project admins.
pub trait DeployAccess: Sync {
    /// Who deploys with `secret`, while it is a deploy credential of `project` that has not
    /// expired.
    fn deployer(
        &self,
        project: &ProjectId,
        secret: &str,
    ) -> impl Future<Output = Result<Option<Deployer>, StoreError>> + Send;

    fn project_admins(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;
}

/// Governance's answer on what the project's admins approved: every use of an endpoint a Grant not
/// revoked allows, with the values it was approved with.
pub trait Approvals: Sync {
    fn approved(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<Use>, StoreError>> + Send;
}

/// Governance's answer on what approving a version's changes takes, under the project's review
/// setting.
pub trait Reviews: Sync {
    /// The review of `version`, by its id and its manifest's hash once it was built, deployed by
    /// `deployed_by`, whose changes wait or no longer do.
    fn review(
        &self,
        project: &ProjectId,
        version: (&VersionId, Option<&str>),
        deployed_by: Option<&PersonId>,
        waits: bool,
    ) -> impl Future<Output = Result<Review, StoreError>> + Send;
}

/// Credentials' answer on whether a key is live for a declared model provider, by its name and
/// kind both.
pub trait ModelKeys: Sync {
    fn entered(
        &self,
        project: &ProjectId,
        name: &str,
        kind: ProviderKind,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}
