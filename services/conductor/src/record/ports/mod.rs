//! What the record needs from outside: where entries are kept, what a run calls, and whether a
//! Grant and a connector's credential allow it.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::governance::{Endpoint, Standing, ToolName};
use crate::ids::{PersonId, ProjectId, RevocationId, RunId};
use crate::runs::RunCall;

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
    /// The person who acted, for what a project admin did.
    pub actor: Option<&'a PersonId>,
    /// The revocation it is about, or that caused a refusal.
    pub revocation: Option<&'a RevocationId>,
    pub kind: EntryKind,
    pub endpoint: Option<&'a Endpoint>,
    pub outcome: Option<&'a str>,
    pub content: Option<&'a str>,
}

pub trait RecordStore: Sync {
    /// A work of `project` that holds `connector`'s calls shared, for a call to be recorded in.
    fn hold(
        &self,
        project: &ProjectId,
        connector: &str,
    ) -> impl Future<Output = Result<Work, StoreError>> + Send;

    /// Appends the entry and its content in one transaction, and returns the entry's id.
    fn append(
        &self,
        project: &ProjectId,
        entry: NewEntry<'_>,
    ) -> impl Future<Output = Result<i64, StoreError>> + Send;

    /// Appends the entry and its content as part of `work`, so they commit with it, and returns
    /// the entry's id.
    fn append_in(
        &self,
        work: &mut Work,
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

    /// Each call recorded through a connector before a revocation was, `through` naming both,
    /// with whether it was recorded more than `seconds` ago and whether it was marked uncertain
    /// since.
    fn calls(
        &self,
        project: &ProjectId,
        through: (&str, &RevocationId),
        seconds: u32,
    ) -> impl Future<Output = Result<Vec<RecordedCall>, StoreError>> + Send;
}

/// A call as recorded: its run, whether it is older than a call may take, and whether it was
/// already marked uncertain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedCall {
    pub run: RunId,
    pub old: bool,
    pub uncertain: bool,
}

/// What a run calls: its tool and endpoint while it is running, and whether it ended.
pub trait RunCheck: Sync {
    fn running_endpoint(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<(ToolName, Endpoint)>, StoreError>> + Send;

    fn call_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<RunCall>, StoreError>> + Send;
}

/// Governance's answer on a tool's Grant for an endpoint, and credentials' on a connector's
/// credential, each read as part of the work the call is recorded in.
pub trait Allowance: Sync {
    fn grant(
        &self,
        work: &mut Work,
        tool: &ToolName,
        endpoint: &Endpoint,
    ) -> impl Future<Output = Result<Standing, StoreError>> + Send;

    fn credential(
        &self,
        work: &mut Work,
        connector: &str,
    ) -> impl Future<Output = Result<Standing, StoreError>> + Send;
}
