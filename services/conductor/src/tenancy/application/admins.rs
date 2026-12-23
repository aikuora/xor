//! A project's admins: the issuers a person may sign in through, the invitation a person
//! redeems to become one, what the team issuer's role claim said, and whether someone already is
//! one. Redeeming an invitation is the only way to become a project admin of an invitation
//! project, and the team issuer's role claim the only way of a team project.

use crate::database::{StoreError, Work};
use crate::ids::{InvitationId, ProjectId};

use super::super::ports::TenancyStore;

/// The issuers a project admin of `project` signs in through, and nothing else about them: the
/// team issuer alone for a team project, or none on an engine without one; the project's own
/// providers for any other.
pub async fn trusted_issuers(
    store: &impl TenancyStore,
    project: &ProjectId,
) -> Result<Vec<String>, StoreError> {
    if store.is_team(project).await? {
        let team = store.team_issuer().map(|team| team.issuer.clone());
        return Ok(team.into_iter().collect());
    }
    store.issuers(project).await
}

/// Whether the builder's team governs `project`, so its admins sign in at the team issuer alone.
pub async fn is_team_project(
    store: &impl TenancyStore,
    project: &ProjectId,
) -> Result<bool, StoreError> {
    store.is_team(project).await
}

/// Keeps, as part of `work`, what the team issuer's role claim said of the person it vouched for as
/// `subject`: a project admin of the team project when it `names` it, refreshed, and no longer one
/// when it does not. The person exists when it names it; an invitation project keeps nothing.
pub async fn keep_claim(
    store: &impl TenancyStore,
    work: &mut Work,
    person: (&str, &str),
    names: bool,
) -> Result<(), StoreError> {
    store.keep_claim(work, person, names).await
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

/// Whether the person `issuer` vouched for as `subject` is a project admin of `project`, by the
/// project's own source of admins.
pub async fn is_project_admin(
    store: &impl TenancyStore,
    project: &ProjectId,
    issuer: &str,
    subject: &str,
) -> Result<bool, StoreError> {
    store.is_project_admin(project, (issuer, subject)).await
}
