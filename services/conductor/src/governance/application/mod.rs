//! Governance's use cases: deciding a tool call from its Grant, recording an approval opened,
//! approving a version's changes, revoking a Grant, in `approvals`, opening, showing, answering and
//! expiring the approval of a step's exact effect, and, in `reviews`, the review setting.

mod approvals;
mod changes;
mod reviews;
mod revocations;

pub use approvals::{
    AnswerError, Opened, Opening, ShowError, ShownApproval, answer, approval_answer,
    cancel_approvals, expire_due, open_approval, projects_with_approvals, refuse, show_approval,
};
pub use changes::{
    Called, ChangesRefusal, GrantView, approve_changes, approved, called, grants, tools_through,
};
pub use reviews::{ReviewError, review_setting, set_review, version_review};
pub use revocations::{RevokeRefusal, revocation, revoke};

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId, RunId, StepId};

use super::domain::{ApprovalState, Decided, ToolName};
use super::ports::{Answer, ApprovalRecorder, GovernanceStore, Versions};

#[derive(Debug, thiserror::Error)]
pub enum DecideError {
    #[error("the project has no Grant for this tool")]
    NoGrant,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The Grants that decide whether `tool` may be called, and whether it waits for approval: one
/// that applies for each endpoint the newest version says the tool uses, with exactly the values
/// it declares, and that version. A project with no version, which only a fixture has, uses what
/// its Grants allow. A tool with no Grant, or with any use no Grant allows, is not called.
pub async fn decide(
    store: &impl GovernanceStore,
    versions: &impl Versions,
    project: &ProjectId,
    tool: &ToolName,
) -> Result<Decided, DecideError> {
    let kept = store.grants(project, tool).await?;
    if kept.is_empty() {
        return Err(DecideError::NoGrant);
    }
    let Some(newest) = versions.newest(project).await? else {
        return Ok(Decided {
            grants: kept.into_iter().map(|each| each.grant).collect(),
            version: None,
        });
    };
    let used: Vec<_> = newest
        .uses
        .iter()
        .filter(|each| each.tool == *tool)
        .collect();
    if used.is_empty() {
        return Err(DecideError::NoGrant);
    }
    let grants = used
        .into_iter()
        .map(|each| {
            kept.iter()
                .find(|grant| grant.values.as_ref() == Some(each))
                .map(|grant| grant.grant.clone())
                .ok_or(DecideError::NoGrant)
        })
        .collect::<Result<_, _>>()?;
    Ok(Decided {
        grants,
        version: Some(newest.version),
    })
}

/// Records, as part of `work`, that the approval of `run`'s step `step` opened and waits for
/// `person`, who asked: the last thing its transaction writes, once every row it moves is held.
pub async fn record_opened(
    recorder: &impl ApprovalRecorder,
    work: &mut Work,
    project: &ProjectId,
    (run, step, person): (&RunId, &StepId, Option<&PersonId>),
) -> Result<(), StoreError> {
    let pending = Answer {
        run,
        step: Some(step),
        state: ApprovalState::Pending,
        asked: person,
        answered: None,
    };
    recorder.record_answer(work, project, pending).await
}
