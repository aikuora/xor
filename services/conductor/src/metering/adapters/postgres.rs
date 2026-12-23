//! Usage in conductor's PostgreSQL, each row confined to its project, added only.

use sqlx::{PgConnection, PgPool};

use crate::database::{StoreError, Work, in_project, unknown};
use crate::ids::{PersonId, ProjectId};

use super::super::domain::{Kind, Period, Quantity};
use super::super::ports::{Metered, UsageStore};

/// Usage's store. It writes only in the work of the entry it meters, and reads a period's usage
/// through its own connections.
#[derive(Clone)]
pub struct PgMetering {
    pool: PgPool,
}

impl PgMetering {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Every quantity metered against one of `entries`, read in the caller's transaction confined to
/// their project, as `(entry, meter, kind, quantity)`, by entry, then meter and kind.
pub async fn usage_of(
    connection: &mut PgConnection,
    entries: &[i64],
) -> Result<Vec<(i64, String, String, i64)>, StoreError> {
    Ok(sqlx::query_as(
        "SELECT entry_id, meter, kind, quantity FROM usage
         WHERE entry_id = ANY($1) ORDER BY entry_id, meter, kind",
    )
    .bind(entries)
    .fetch_all(connection)
    .await?)
}

/// A kind's quantity for one person, as the period's query sums it.
type PeriodRow = (String, String, Option<String>, i64);

fn period_row(
    (meter, kind, person, quantity): PeriodRow,
) -> Result<(Kind, Option<PersonId>, u64), StoreError> {
    let kind = Kind::parse(&meter, &kind).ok_or_else(|| unknown(&kind))?;
    let person = person
        .map(|person| PersonId::parse(&person).map_err(|error| unknown(&error.0)))
        .transpose()?;
    let quantity = u64::try_from(quantity).map_err(|_| unknown(&quantity.to_string()))?;
    Ok((kind, person, quantity))
}

impl UsageStore for PgMetering {
    async fn add(
        &self,
        work: &mut Work,
        project: &ProjectId,
        (entry, person): Metered<'_>,
        quantities: &[Quantity],
    ) -> Result<(), StoreError> {
        for each in quantities {
            sqlx::query(
                "INSERT INTO usage (project_id, entry_id, meter, kind, quantity, person_id)
                 VALUES ($1::uuid, $2, $3, $4, $5, $6::uuid)",
            )
            .bind(project.as_str())
            .bind(entry)
            .bind(each.kind.meter().as_str())
            .bind(each.kind.as_str())
            .bind(i64::try_from(each.count).unwrap_or(i64::MAX))
            .bind(person.map(PersonId::as_str))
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

    /// A kind's sum is cast back to `bigint`, which it fits: each quantity is a `bigint` above
    /// zero, and summing past its range fails the read rather than answering less.
    async fn in_period(
        &self,
        project: &ProjectId,
        period: &Period,
    ) -> Result<Vec<(Kind, Option<PersonId>, u64)>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let rows: Vec<PeriodRow> = sqlx::query_as(
            "SELECT meter, kind, person_id::text, sum(quantity)::bigint FROM usage
             WHERE recorded_at >= $1::timestamptz AND recorded_at < $2::timestamptz
             GROUP BY meter, kind, person_id
             ORDER BY meter, kind, person_id NULLS LAST",
        )
        .bind(period.from.as_str())
        .bind(period.to.as_str())
        .fetch_all(&mut *transaction)
        .await?;
        transaction.commit().await?;
        rows.into_iter().map(period_row).collect()
    }
}
