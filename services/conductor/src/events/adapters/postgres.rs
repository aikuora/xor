//! The feed in conductor's PostgreSQL. `event` holds every project's events, isolated by the
//! operator that runs each, so every read sets the reader's operator first. A reader's floor, its
//! oldest event and its page are read in one statement, so retention is wholly before or wholly
//! after it.

use sqlx::{PgConnection, PgPool, Postgres, Transaction};

use crate::database::{StoreError, in_project, unknown};

use super::super::domain::{Event, Kept, Reader};
use super::super::ports::EventStore;

/// The setting `event`'s policy reads the current operator from.
const OPERATOR_SETTING: &str = "xor.operator_id";
/// The channel the writer tells, at each commit, the last position it wrote.
pub const FEED_CHANNEL: &str = "xor_feed";
/// The lock only one writer, or retention, holds at once, until its transaction ends, so
/// positions commit in the order they were given.
pub const FEED_LOCK: &str = "SELECT pg_advisory_xact_lock(hashtext('xor.feed'))";

/// The engine's floor, its oldest event, and its events after `$1`, or after the floor, at most
/// `$2`, by position. The floor is one number for every operator, since retention deletes by
/// position across the engine.
const ENGINE_PAGE: &str = "
    SELECT f.position AS floor, (SELECT min(position) FROM event) AS oldest, e.at, e.body
    FROM feed_floor f
    LEFT JOIN LATERAL (
        SELECT position AS at, (body || jsonb_build_object('position', position::text))::text AS body
        FROM event WHERE position > greatest($1, f.position) ORDER BY position LIMIT $2
    ) e ON true
    ORDER BY e.at";

/// The project `$3`'s floor, its oldest event, and its events after `$1`, or after the floor, at
/// most `$2`, by `seq`.
const PROJECT_PAGE: &str = "
    WITH f AS (SELECT coalesce((SELECT floor_seq FROM feed_head), 0) AS floor)
    SELECT f.floor, (SELECT min(seq) FROM event WHERE project_id = $3::uuid) AS oldest, e.at, e.body
    FROM f
    LEFT JOIN LATERAL (
        SELECT seq AS at, (body || jsonb_build_object('position', position::text))::text AS body
        FROM event WHERE project_id = $3::uuid AND seq > greatest($1, f.floor)
        ORDER BY seq LIMIT $2
    ) e ON true
    ORDER BY e.at";

/// A row of a page: the floor and the oldest event on every row, and an event on each, but on the
/// only row of an empty page.
type PageRow = (i64, Option<i64>, Option<i64>, Option<String>);

/// The feed's reads, each through a connection of the pool.
#[derive(Clone)]
pub struct PgEvents {
    pub(crate) pool: PgPool,
}

impl PgEvents {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Makes `connection`'s transaction see and write only `operator`'s events.
pub async fn as_operator(connection: &mut PgConnection, operator: &str) -> Result<(), StoreError> {
    sqlx::query("SELECT set_config($1, $2, true)")
        .bind(OPERATOR_SETTING)
        .bind(operator)
        .execute(connection)
        .await?;
    Ok(())
}

/// A transaction that reads only what `reader` may: its operator's events, and its project's head.
async fn reading(
    pool: &PgPool,
    reader: &Reader,
) -> Result<Transaction<'static, Postgres>, StoreError> {
    let mut transaction = match reader {
        Reader::Engine(_) => pool.begin().await?,
        Reader::Project(_, project) => in_project(pool, project).await?,
    };
    as_operator(&mut transaction, reader.operator().as_str()).await?;
    Ok(transaction)
}

fn kept_of(rows: Vec<PageRow>) -> Result<Kept, StoreError> {
    let mut kept = Kept::default();
    for (floor, oldest, at, body) in rows {
        (kept.floor, kept.oldest) = (floor, oldest);
        if let (Some(at), Some(body)) = (at, body) {
            let event: Event =
                serde_json::from_str(&body).map_err(|_| unknown(&format!("event {at}")))?;
            kept.events.push((at, event));
        }
    }
    Ok(kept)
}

impl EventStore for PgEvents {
    async fn kept(&self, reader: &Reader, after: i64, limit: u32) -> Result<Kept, StoreError> {
        let mut transaction = reading(&self.pool, reader).await?;
        let (page, project) = match reader {
            Reader::Engine(_) => (ENGINE_PAGE, None),
            Reader::Project(_, project) => (PROJECT_PAGE, Some(project.as_str())),
        };
        let mut query = sqlx::query_as(page).bind(after).bind(i64::from(limit));
        if let Some(project) = project {
            query = query.bind(project);
        }
        let rows: Vec<PageRow> = query.fetch_all(&mut *transaction).await?;
        transaction.commit().await?;
        kept_of(rows)
    }
}
