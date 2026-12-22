//! Metering's use cases: counting what an answered model call consumed, and reading it back.

use protocol::Usage;

use crate::database::{StoreError, Work};
use crate::ids::ProjectId;

use super::domain::model_tokens;
use super::ports::UsageStore;

/// Meters, as part of `work`, the tokens `usage` reports against the outcome entry `entry`, one
/// quantity per kind it reports. The work is the outcome's own, so the outcome is never kept
/// without its usage, nor its usage without the outcome, and a second outcome of one call, which
/// the record refuses, meters nothing.
pub async fn meter_model_tokens(
    store: &impl UsageStore,
    work: &mut Work,
    project: &ProjectId,
    (entry, usage): (i64, &Usage),
) -> Result<(), StoreError> {
    store.add(work, project, entry, &model_tokens(usage)).await
}

/// The model tokens metered against each of `entries`, read as part of `work`, as `(entry, kind,
/// quantity)`; an entry with none reported has no row.
pub async fn model_tokens_of(
    store: &impl UsageStore,
    work: &mut Work,
    entries: &[i64],
) -> Result<Vec<(i64, String, i64)>, StoreError> {
    store.model_tokens_of(work, entries).await
}
