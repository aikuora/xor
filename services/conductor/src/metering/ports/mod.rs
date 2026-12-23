//! What metering needs from outside: where quantities are kept.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId};

use super::domain::{Kind, Period, Quantity};

/// The record entry usage is metered against, and the person who asked for what it records, if
/// one is known.
pub type Metered<'a> = (i64, Option<&'a PersonId>);

pub trait UsageStore: Sync {
    /// Keeps, as part of `work`, each of `quantities` against the record entry `metered` names,
    /// for its person.
    fn add(
        &self,
        work: &mut Work,
        project: &ProjectId,
        metered: Metered<'_>,
        quantities: &[Quantity],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Every model token quantity kept against one of `entries`, read as part of `work`, as
    /// `(entry, kind, quantity)`.
    fn model_tokens_of(
        &self,
        work: &mut Work,
        entries: &[i64],
    ) -> impl Future<Output = Result<Vec<(i64, String, i64)>, StoreError>> + Send;

    /// `project`'s usage metered in `period`, summed per kind and person, ordered by kind, then
    /// person.
    fn in_period(
        &self,
        project: &ProjectId,
        period: &Period,
    ) -> impl Future<Output = Result<Vec<(Kind, Option<PersonId>, u64)>, StoreError>> + Send;
}
