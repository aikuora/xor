//! Metering's use cases: counting what an answered model call consumed.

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
