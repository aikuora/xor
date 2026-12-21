//! Usage in conductor's PostgreSQL, each row confined to its project, added only.

use crate::database::{StoreError, Work};
use crate::ids::ProjectId;

use super::super::domain::Quantity;
use super::super::ports::UsageStore;

/// Usage's store; it only writes in the work of the outcome it meters, so it holds no connections
/// of its own.
#[derive(Clone, Copy, Default)]
pub struct PgMetering;

impl UsageStore for PgMetering {
    async fn add(
        &self,
        work: &mut Work,
        project: &ProjectId,
        entry: i64,
        quantities: &[Quantity],
    ) -> Result<(), StoreError> {
        for each in quantities {
            sqlx::query(
                "INSERT INTO usage (project_id, entry_id, meter, kind, quantity)
                 VALUES ($1::uuid, $2, $3, $4, $5)",
            )
            .bind(project.as_str())
            .bind(entry)
            .bind(each.meter.as_str())
            .bind(each.kind.as_str())
            .bind(i64::from(each.count))
            .execute(work.connection())
            .await?;
        }
        Ok(())
    }

    async fn model_tokens_of(
        &self,
        work: &mut Work,
        entries: &[i64],
    ) -> Result<Vec<(i64, String, i64)>, StoreError> {
        Ok(sqlx::query_as(
            "SELECT entry_id, kind, quantity FROM usage
             WHERE meter = 'model_tokens' AND entry_id = ANY($1) ORDER BY entry_id, kind",
        )
        .bind(entries)
        .fetch_all(work.connection())
        .await?)
    }
}
