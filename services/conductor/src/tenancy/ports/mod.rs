//! What tenancy needs from outside: where operators, projects and credentials are kept.

use std::future::Future;

use crate::database::StoreError;
use crate::ids::{OperatorId, ProjectId};

use super::domain::NewProject;

/// A project just made: its id, and the token of its first tenant admin's invitation, shown once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    pub project: ProjectId,
    pub invitation_token: String,
}

/// A deploy credential just made: its secret, shown once, and when it expires (RFC 3339, UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployCredential {
    pub secret: String,
    pub expires_at: String,
}

pub trait TenancyStore: Sync {
    /// Makes the first operator's credential, unless one exists; its secret, shown once.
    fn make_first_operator(
        &self,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;

    /// The operator whose credential `secret` is.
    fn operator(
        &self,
        secret: &str,
    ) -> impl Future<Output = Result<Option<OperatorId>, StoreError>> + Send;

    /// Makes `project` for `operator`, with its trusted identity providers and the invitation of its
    /// first tenant admin.
    fn create_project(
        &self,
        operator: &OperatorId,
        project: &NewProject,
    ) -> impl Future<Output = Result<Created, StoreError>> + Send;

    /// Whether `project` exists and `operator` made it.
    fn made_by(
        &self,
        project: &ProjectId,
        operator: &OperatorId,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// Makes a credential that lets a builder deploy `project` for `seconds`.
    fn make_deploy_credential(
        &self,
        project: &ProjectId,
        seconds: i32,
    ) -> impl Future<Output = Result<DeployCredential, StoreError>> + Send;

    /// Whether `secret` is a deploy credential of `project` that has not expired; one of another
    /// project is not found, since the query runs inside `project`.
    fn deploy_credential_valid(
        &self,
        project: &ProjectId,
        secret: &str,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// How many tenant admins `project` has, counting each invited one.
    fn tenant_admins(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;
}
