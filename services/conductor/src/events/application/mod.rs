//! Reading the feed: a reader's events after its cursor, as the cursors' rule answers it.

use crate::database::StoreError;

use super::domain::{Read, Reader, read};
use super::ports::EventStore;

/// What `reader` gets at `cursor`, at most `limit` events.
pub async fn read_feed(
    store: &impl EventStore,
    reader: &Reader,
    (cursor, limit): (Option<i64>, u32),
) -> Result<Read, StoreError> {
    let kept = store
        .kept(reader, cursor.unwrap_or_default(), limit)
        .await?;
    Ok(read(cursor, kept))
}
