//! What the record needs from outside: where entries are kept, and whether a run is running.

use std::future::Future;

use crate::database::StoreError;
use crate::governance::Endpoint;
use crate::ids::{ProjectId, RunId};

use super::domain::EntryKind;

/// An entry to append; its content, when it has one, is kept apart from it.
pub struct NewEntry<'a> {
    pub run: &'a RunId,
    pub kind: EntryKind,
    pub endpoint: Option<&'a Endpoint>,
    pub outcome: Option<&'a str>,
    pub content: Option<&'a str>,
}

pub trait RecordStore: Sync {
    /// Appends the entry and its content in one transaction, and returns the entry's id.
    fn append(
        &self,
        project: &ProjectId,
        entry: NewEntry<'_>,
    ) -> impl Future<Output = Result<i64, StoreError>> + Send;
}

/// The endpoint of a run while it is running.
pub trait RunCheck: Sync {
    fn running_endpoint(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<Endpoint>, StoreError>> + Send;
}
