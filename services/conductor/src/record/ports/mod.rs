//! What the record needs from outside: where entries are kept, and whether a run is running.

use std::future::Future;

use crate::database::StoreError;
use crate::governance::Endpoint;
use crate::ids::{ProjectId, RunId};

use super::domain::EntryKind;

/// Whom an OIDC provider vouched for: its issuer and their subject there, always together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Vouched<'a> {
    pub issuer: &'a str,
    pub subject: &'a str,
}

/// An entry to append; its content, when it has one, is kept apart from it.
pub struct NewEntry<'a> {
    /// The run it is about; `None` for what happens outside a run, such as a sign-in.
    pub run: Option<&'a RunId>,
    /// The person it is about, as their provider vouched for them.
    pub person: Option<Vouched<'a>>,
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

    /// How many entries of `kind` about `person` were appended in the last `seconds`.
    fn count_about(
        &self,
        project: &ProjectId,
        kind: EntryKind,
        person: Vouched<'_>,
        seconds: u32,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;
}

/// The endpoint of a run while it is running.
pub trait RunCheck: Sync {
    fn running_endpoint(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<Endpoint>, StoreError>> + Send;
}
