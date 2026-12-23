//! The feed's writer, which every replica starts and one runs at a time: a lock held by a
//! connection of its own elects it, and the others try again every 5 seconds. Elected, it copies
//! each project whose record is ahead of its place in the feed, on that same connection, which
//! takes the feed's lock again in each transaction, woken by each entry's commit and by a sweep
//! every second that catches a lost notification; and it deletes what retention no longer keeps
//! once at once, then every hour. Once its connection fails, it lets go and is elected again.

use std::time::Duration;

use sqlx::postgres::PgListener;
use sqlx::{ConnectOptions, PgConnection, PgPool};
use tokio::time::Instant;

use crate::database::{StoreError, projects_answered};

use super::super::domain::Retention;
use super::copy::{copy, retain};

/// The session lock that elects one writer: the feed's lock, which the writer's own transactions
/// then take again without waiting.
const ELECTION: &str = "SELECT pg_try_advisory_lock(hashtext('xor.feed'))";
/// The channel each entry's commit tells its project on.
const RECORD_CHANNEL: &str = "xor_record";
const PROJECTS_TO_FEED: &str = "SELECT id::text FROM projects_to_feed() AS id";
/// How long a replica not elected waits before it tries again.
const RETRY: Duration = Duration::from_secs(5);
/// How long the writer waits for an entry's commit before it looks anyway.
const SWEEP: Duration = Duration::from_secs(1);
/// How often retention runs.
const RETAIN_EVERY: Duration = Duration::from_secs(3600);

/// Runs the feed's writer until the process stops, each event's source the platform's `origin`.
pub async fn serve_feed(pool: PgPool, origin: String, retention: Retention) {
    loop {
        if let Ok(Some(connection)) = elected(&pool).await {
            // A failure ends the writer's term; the lock goes with its connection.
            let _ = write(&pool, connection, (&origin, retention)).await;
        }
        tokio::time::sleep(RETRY).await;
    }
}

/// A connection of the writer's own holding the lock that elects it, unless another holds it.
async fn elected(pool: &PgPool) -> Result<Option<PgConnection>, StoreError> {
    let mut connection = pool.connect_options().connect().await?;
    let won: bool = sqlx::query_scalar(ELECTION)
        .fetch_one(&mut connection)
        .await?;
    Ok(won.then_some(connection))
}

/// Writes the feed on `connection` until it fails.
async fn write(
    pool: &PgPool,
    mut connection: PgConnection,
    (origin, retention): (&str, Retention),
) -> Result<(), StoreError> {
    let mut listener = PgListener::connect_with(pool).await?;
    listener.listen(RECORD_CHANNEL).await?;
    let mut retained = Instant::now();
    retain(&mut connection, retention).await?;
    loop {
        if retained.elapsed() >= RETAIN_EVERY {
            retained = Instant::now();
            retain(&mut connection, retention).await?;
        }
        // Commits told meanwhile are copied by this pass.
        while listener.next_buffered().is_some() {}
        feed(pool, &mut connection, origin).await?;
        if let Ok(Err(_)) = tokio::time::timeout(SWEEP, listener.recv()).await {
            // The listening connection comes back at the next wait; the sweep covers what it missed.
            tokio::time::sleep(SWEEP).await;
        }
    }
}

/// Copies every project's entries not yet in the feed, on `connection`.
pub async fn feed(
    pool: &PgPool,
    connection: &mut PgConnection,
    origin: &str,
) -> Result<(), StoreError> {
    for project in projects_answered(pool, PROJECTS_TO_FEED).await? {
        copy(connection, origin, &project).await?;
    }
    Ok(())
}
