//! A project's admins: the issuers a person may sign in through, the invitation a person
//! redeems to become one, and whether someone already is one. Redeeming an invitation is the only
//! way to become a project admin.

use crate::database::{StoreError, Work};
use crate::ids::{InvitationId, ProjectId};

use super::super::ports::TenancyStore;

/// The issuers `project` trusts, and nothing else about them.
pub async fn trusted_issuers(
    store: &impl TenancyStore,
    project: &ProjectId,
) -> Result<Vec<String>, StoreError> {
    store.issuers(project).await
}

/// The invitation of `project` whose token is `token`, while it can still be redeemed.
pub async fn open_invitation(
    store: &impl TenancyStore,
    project: &ProjectId,
    token: &str,
) -> Result<Option<InvitationId>, StoreError> {
    store.open_invitation(project, token).await
}

/// Names, as part of `work`, the person `issuer` vouched for as `subject` a project admin of
/// `project` with `invitation`, which this uses up; `false` when someone already redeemed it.
pub async fn redeem(
    store: &impl TenancyStore,
    work: &mut Work,
    project: &ProjectId,
    invitation: &InvitationId,
    person: (&str, &str),
) -> Result<bool, StoreError> {
    store.redeem(work, project, invitation, person).await
}

/// Whether the person `issuer` vouched for as `subject` is a project admin of `project`.
pub async fn is_project_admin(
    store: &impl TenancyStore,
    project: &ProjectId,
    issuer: &str,
    subject: &str,
) -> Result<bool, StoreError> {
    store.is_project_admin(project, (issuer, subject)).await
}
