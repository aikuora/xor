//! Copying a project's entries into the feed, and retention, each in transactions of the writer's
//! own connection that first take the feed's lock. Under it, a project's place in the feed is read
//! fresh, so two writers never copy an entry twice, and positions are given one transaction after
//! another, in `seq` order within each, so each commits after every lower one.

use sqlx::{Connection, PgConnection};

use crate::database::StoreError;
use crate::ids::{OperatorId, ProjectId};
use crate::record::Logged;
use crate::{governance, metering, record, runs, tenancy};

use super::super::domain::{Known, Retention, event_of};
use super::postgres::{FEED_CHANNEL, FEED_LOCK, as_operator};

/// The entries one transaction copies at most.
pub const BATCH: u32 = 500;
/// The nil uuid, which no project or operator has, for retention's transaction, whose own policies
/// read across every project; with it, the projects' and operators' policies match nothing.
const NOBODY: &str = "00000000-0000-0000-0000-000000000000";

/// Writes the events `$3` and `$4` hold, by `seq`, in that order, for the project `$1` that the
/// operator `$2` runs; moves the project's place in the feed to the last; and tells the readers the
/// last position given, at commit.
const FEED: &str = "
    WITH fed AS (
        INSERT INTO event (project_id, seq, operator_id, body)
        SELECT $1::uuid, e.seq, $2::uuid, e.body::jsonb
        FROM unnest($3::bigint[], $4::text[]) WITH ORDINALITY AS e(seq, body, n)
        ORDER BY e.n
        RETURNING position, seq
    ), head AS (
        INSERT INTO feed_head (project_id, seq) SELECT $1::uuid, max(seq) FROM fed
        ON CONFLICT (project_id) DO UPDATE SET seq = excluded.seq
    )
    SELECT pg_notify($5, max(position)::text) FROM fed";

/// Deletes every event fed more than `$1` seconds ago, with every lower position, raising each
/// project's floor: the highest position it deleted.
const EXPIRE: &str = "SELECT highest FROM expire_events(now() - make_interval(secs => $1))";

/// Copies every entry of `project` not yet in the feed, at most `BATCH` per transaction, each
/// event's source the platform's `origin` and the project.
pub async fn copy(
    connection: &mut PgConnection,
    origin: &str,
    project: &ProjectId,
) -> Result<(), StoreError> {
    let source = format!("{origin}/v1/projects/{project}");
    while copy_batch(connection, &source, project).await? == BATCH as usize {}
    Ok(())
}

/// Copies the next entries of `project`, in one transaction: how many.
async fn copy_batch(
    connection: &mut PgConnection,
    source: &str,
    project: &ProjectId,
) -> Result<usize, StoreError> {
    let mut transaction = connection.begin().await?;
    let Some((operator, after)) = feeding(&mut transaction, project).await? else {
        return Ok(0);
    };
    let entries = record::logged(&mut transaction, after, BATCH).await?;
    if entries.is_empty() {
        return Ok(0);
    }
    let copied = entries.len();
    let (seqs, bodies) = events_of(&mut transaction, source, entries).await?;
    sqlx::query(FEED)
        .bind(project.as_str())
        .bind(operator.as_str())
        .bind(seqs)
        .bind(bodies)
        .bind(FEED_CHANNEL)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(copied)
}

/// Takes the feed's lock in `connection`'s transaction and confines it to `project` and the
/// operator that runs it: that operator, and the project's place in the feed; `None` for no such
/// project.
async fn feeding(
    connection: &mut PgConnection,
    project: &ProjectId,
) -> Result<Option<(OperatorId, i64)>, StoreError> {
    sqlx::query(FEED_LOCK).execute(&mut *connection).await?;
    sqlx::query("SELECT set_config('xor.project_id', $1, true)")
        .bind(project.as_str())
        .execute(&mut *connection)
        .await?;
    let Some(operator) = tenancy::operator_of(connection).await? else {
        return Ok(None);
    };
    as_operator(connection, operator.as_str()).await?;
    let after = sqlx::query_scalar("SELECT coalesce((SELECT seq FROM feed_head), 0)")
        .fetch_one(connection)
        .await?;
    Ok(Some((operator, after)))
}

/// `entries` as the `seq` and body of each event, in order, with what the other modules keep about
/// them; each body without its position, which is given as the event is written and added as it
/// is read.
async fn events_of(
    connection: &mut PgConnection,
    source: &str,
    entries: Vec<Logged>,
) -> Result<(Vec<i64>, Vec<String>), StoreError> {
    let known = known(connection, &entries).await?;
    let (mut seqs, mut bodies) = (Vec::new(), Vec::new());
    for entry in entries {
        seqs.push(entry.seq);
        let mut body = serde_json::to_value(event_of(source, entry, &known))
            .map_err(|error| StoreError::Unknown(error.to_string()))?;
        if let Some(fields) = body.as_object_mut() {
            fields.remove("position");
        }
        bodies.push(body.to_string());
    }
    Ok((seqs, bodies))
}

/// What the other modules keep about `entries`, read in the transaction confined to their project.
async fn known(connection: &mut PgConnection, entries: &[Logged]) -> Result<Known, StoreError> {
    let ids: Vec<i64> = entries.iter().map(|entry| entry.id).collect();
    let runs: Vec<String> = entries.iter().filter_map(|e| e.ids.run.clone()).collect();
    let steps: Vec<String> = entries.iter().filter_map(|e| e.ids.step.clone()).collect();
    let usage = metering::usage_of(connection, &ids).await?;
    let (tools, endpoints) = runs::names_of(connection, (&runs, &steps)).await?;
    let approvals = governance::approvals_of(connection, &steps).await?;
    Ok(Known {
        usage,
        tools,
        endpoints,
        approvals,
    })
}

/// Deletes the events fed longer ago than `retention` keeps them, and raises the floors.
pub async fn retain(connection: &mut PgConnection, retention: Retention) -> Result<(), StoreError> {
    expire(connection, f64::from(retention.seconds())).await
}

/// Deletes the events fed more than `seconds` ago, with every lower position, and raises the
/// floors, in one transaction.
pub(crate) async fn expire(connection: &mut PgConnection, seconds: f64) -> Result<(), StoreError> {
    let mut transaction = connection.begin().await?;
    sqlx::query(FEED_LOCK).execute(&mut *transaction).await?;
    sqlx::query(
        "SELECT set_config('xor.project_id', $1, true), set_config('xor.operator_id', $1, true)",
    )
    .bind(NOBODY)
    .execute(&mut *transaction)
    .await?;
    let highest: i64 = sqlx::query_scalar(EXPIRE)
        .bind(seconds)
        .fetch_one(&mut *transaction)
        .await?;
    sqlx::query("UPDATE feed_floor SET position = greatest(position, $1)")
        .bind(highest)
        .execute(&mut *transaction)
        .await?;
    transaction.commit().await?;
    Ok(())
}
