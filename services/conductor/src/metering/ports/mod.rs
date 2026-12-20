//! What metering needs from outside: where quantities are kept.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::ids::ProjectId;

use super::domain::Quantity;

pub trait UsageStore: Sync {
    /// Keeps, as part of `work`, each of `quantities` against the record entry `entry`.
    fn add(
        &self,
        work: &mut Work,
        project: &ProjectId,
        entry: i64,
        quantities: &[Quantity],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}
