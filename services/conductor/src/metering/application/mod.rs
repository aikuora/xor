//! Metering's use cases: counting what an answered model call consumed, each execution and each
//! run attempt's compute, each against its record entry and for the person who asked, and reading
//! them back.

use protocol::Usage;

use crate::database::{StoreError, Work};
use crate::ids::ProjectId;

use super::domain::{Execution, Period, Total, compute, execution, model_tokens, totals};
use super::ports::{Metered, UsageStore};

/// Meters, as part of `work`, the tokens `usage` reports against the outcome entry `metered`
/// names, one quantity per kind it reports. The work is the outcome's own, so the outcome is never
/// kept without its usage, nor its usage without the outcome, and a second outcome of one call,
/// which the record refuses, meters nothing.
pub async fn meter_model_tokens(
    store: &impl UsageStore,
    work: &mut Work,
    project: &ProjectId,
    metered: Metered<'_>,
    usage: &Usage,
) -> Result<(), StoreError> {
    store
        .add(work, project, metered, &model_tokens(usage))
        .await
}

/// Meters, as part of `work`, one `execution` against the entry `metered` names, which records it
/// once: a run's first start for a tool call, the call recorded before it leaves for an external
/// call.
pub async fn meter_execution(
    store: &impl UsageStore,
    work: &mut Work,
    project: &ProjectId,
    metered: Metered<'_>,
    executed: Execution,
) -> Result<(), StoreError> {
    store
        .add(work, project, metered, &[execution(executed)])
        .await
}

/// Meters, as part of `work`, the compute of a run's attempt that spent `run_micros` in `sandbox`
/// against the entry `metered` names, which records how that attempt ended.
pub async fn meter_compute(
    store: &impl UsageStore,
    work: &mut Work,
    project: &ProjectId,
    metered: Metered<'_>,
    run_micros: u64,
) -> Result<(), StoreError> {
    let quantities: Vec<_> = compute(run_micros).into_iter().collect();
    store.add(work, project, metered, &quantities).await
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

/// `project`'s usage metered in `period`: a total per meter and kind it used, each with its
/// quantity per person who asked.
pub async fn usage_in(
    store: &impl UsageStore,
    project: &ProjectId,
    period: &Period,
) -> Result<Vec<Total>, StoreError> {
    Ok(totals(store.in_period(project, period).await?))
}
