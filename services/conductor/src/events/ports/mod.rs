//! What the feed asks of its store.

use std::future::Future;

use crate::database::StoreError;

use super::domain::{Kept, Reader};

pub trait EventStore {
    /// What the feed keeps for `reader` at one moment: its floor, its oldest event, and at most
    /// `limit` of its events after `after`, or after the floor when that is higher, in order.
    fn kept(
        &self,
        reader: &Reader,
        after: i64,
        limit: u32,
    ) -> impl Future<Output = Result<Kept, StoreError>> + Send;
}
