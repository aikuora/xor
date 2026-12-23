//! The review setting: read by a project admin, set by one as an act, recorded with them, and
//! turned on only while the project has two project admins; and the review of a version, as
//! reading it answers.

use crate::database::StoreError;
use crate::ids::{PersonId, ProjectId, VersionId};

use super::super::domain::{Approved, Held, Review, ReviewRefusal, review, settable};
use super::super::ports::{Admins, GovernanceStore, ReviewRecorder, ReviewStore, Setting};

#[derive(Debug, thiserror::Error)]
pub enum ReviewError {
    #[error(transparent)]
    Refused(#[from] ReviewRefusal),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The review setting of `project`; `None` while it was never set, which does not require a
/// review.
pub async fn review_setting(
    store: &impl ReviewStore,
    project: &ProjectId,
) -> Result<Option<Setting>, StoreError> {
    store.setting(project).await
}

/// Sets, as `person`, whether `project` requires a review, recorded with them in the transaction
/// that sets it. Turning it on is refused, and the refusal recorded, while the project has fewer
/// than two project admins.
pub async fn set_review(
    (store, admins, recorder): (
        &(impl GovernanceStore + ReviewStore),
        &impl Admins,
        &impl ReviewRecorder,
    ),
    (project, person): (&ProjectId, &PersonId),
    required: bool,
) -> Result<(), ReviewError> {
    let acting = (project, person);
    let admitted = settable(required, admins.project_admins(project).await?);
    if let Err(refusal) = admitted {
        recorder
            .record_review_refused(acting, refusal, None)
            .await?;
        return Err(refusal.into());
    }
    let mut work = store.begin(project).await?;
    store.hold_review(&mut work, project).await?;
    store.set(&mut work, acting, required).await?;
    recorder.record_setting(&mut work, acting, required).await?;
    work.commit().await?;
    Ok(())
}

/// The review of `version` of `project`, kept with the manifest of hash `hash` once it was built,
/// deployed by `deployed_by`, whose changes wait or no longer do.
pub async fn version_review(
    store: &impl ReviewStore,
    project: &ProjectId,
    (version, hash): (&VersionId, Option<&str>),
    deployed_by: Option<&PersonId>,
    waits: bool,
) -> Result<Review, StoreError> {
    let required = store
        .setting(project)
        .await?
        .is_some_and(|setting| setting.required);
    let reviewed_by = match hash {
        Some(hash) => {
            let reviewed = Approved {
                version: version.clone(),
                hash: hash.to_owned(),
            };
            store.reviewer(project, &reviewed).await?
        }
        None => None,
    };
    let held = Held {
        required,
        deployed_by,
        reviewed_by: reviewed_by.as_ref(),
    };
    Ok(review(&held, waits))
}
