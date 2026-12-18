//! Revoking a Grant: it no longer allows anything, the runs waiting or queued on it fail, and the
//! revocation is confirmed once every call recorded through it has ended or is marked uncertain.

use crate::database::StoreError;
use crate::ids::{GrantId, PersonId, ProjectId, RevocationId};

use super::super::domain::Scope;
use super::super::ports::{ApprovalRecorder, GovernanceStore, Kept, RunQueue};

/// What a run that waited on a revoked Grant ends with.
pub const REVOKED: &str = "the Grant of its tool for its endpoint was revoked";

#[derive(Debug, thiserror::Error)]
pub enum RevokeRefusal {
    #[error("no such Grant, or it was already revoked")]
    NotFound,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The calls a revoked Grant allowed: its tool's, to its endpoint.
fn scope(kept: &Kept) -> Scope {
    Scope {
        connector: kept.grant.endpoint.connector.clone(),
        use_of: Some((kept.tool.clone(), kept.grant.endpoint.name.clone())),
    }
}

/// Revokes `grant` as `person`: from now on no call it allowed is recorded, and the runs waiting or
/// queued on it fail, each recorded with the revocation.
pub async fn revoke(
    store: &impl GovernanceStore,
    queue: &impl RunQueue,
    recorder: &impl ApprovalRecorder,
    (project, person): (&ProjectId, &PersonId),
    grant: &GrantId,
) -> Result<RevocationId, RevokeRefusal> {
    let kept = store
        .revoke(project, grant, person)
        .await?
        .ok_or(RevokeRefusal::NotFound)?;
    let refused = queue.fail(project, &scope(&kept), REVOKED).await?;
    let revocation = RevocationId::from(kept.id);
    recorder
        .record_revocation(project, person, &revocation, &refused)
        .await?;
    Ok(revocation)
}

/// Whether the revocation of `grant` is confirmed; `None` when `grant` is no revoked Grant.
pub async fn revocation(
    store: &impl GovernanceStore,
    recorder: &impl ApprovalRecorder,
    project: &ProjectId,
    grant: &GrantId,
) -> Result<Option<bool>, StoreError> {
    let Some(kept) = store.revoked(project, grant).await? else {
        return Ok(None);
    };
    Ok(Some(recorder.settled(project, &scope(&kept)).await?))
}
