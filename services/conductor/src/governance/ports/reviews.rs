//! What the review setting needs from outside: where the setting and each version's review are
//! kept, tenancy's count of the project's admins, and the record of each change and refusal.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId, VersionId};

use super::super::domain::{Approved, ReviewRefusal};

/// A project's review setting as it is kept: whether it requires a review, and who set it when, in
/// RFC 3339 in UTC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    pub required: bool,
    pub set_by: PersonId,
    pub set_at: String,
}

pub trait ReviewStore: Sync {
    /// Holds, as part of `work`, the review of `project` until the work ends, so its approvals of
    /// changes and changes of its setting happen one after the other, each judged on what the one
    /// before left.
    fn hold_review(
        &self,
        work: &mut Work,
        project: &ProjectId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The project's review setting; `None` for a project that never set it.
    fn setting(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<Setting>, StoreError>> + Send;

    /// As `setting`, read as part of `work`.
    fn setting_in(
        &self,
        work: &mut Work,
    ) -> impl Future<Output = Result<Option<Setting>, StoreError>> + Send;

    /// Sets, as part of `work`, whether the project requires a review, as `person` set it now.
    fn set(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        required: bool,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The project admin who reviewed the changes of the version `reviewed` names with its
    /// manifest's hash, if one did.
    fn reviewer(
        &self,
        project: &ProjectId,
        reviewed: &Approved,
    ) -> impl Future<Output = Result<Option<PersonId>, StoreError>> + Send;

    /// As `reviewer`, read as part of `work`.
    fn reviewer_in(
        &self,
        work: &mut Work,
        reviewed: &Approved,
    ) -> impl Future<Output = Result<Option<PersonId>, StoreError>> + Send;

    /// Keeps, as part of `work`, that `person` reviewed the changes of the version `reviewed` names.
    fn review(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        reviewed: &Approved,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// Tenancy's count of the project's admins.
pub trait Admins: Sync {
    fn project_admins(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;
}

/// The record of the review setting's changes, of each review, and of each refusal.
pub trait ReviewRecorder: Sync {
    /// Records, as part of `work`, that `person` turned the setting on, when `required`, or off.
    fn record_setting(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        required: bool,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records, as part of `work`, that `person` reviewed the changes of `version`, which wait for
    /// another project admin.
    fn record_review(
        &self,
        work: &mut Work,
        acting: (&ProjectId, &PersonId),
        version: &VersionId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records that the setting refused `person` for `refusal`, approving the changes of `version`
    /// when it names one and else changing the setting, unless they had as many refusals recorded
    /// as the record keeps per person within its period.
    fn record_review_refused(
        &self,
        acting: (&ProjectId, &PersonId),
        refusal: ReviewRefusal,
        version: Option<&VersionId>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}
