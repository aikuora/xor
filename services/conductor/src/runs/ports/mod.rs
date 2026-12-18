//! What runs need from outside: where runs are kept, governance's decision, and the record.

use std::future::Future;

use serde_json::Value;

use crate::database::StoreError;
use crate::governance::{DecideError, Endpoint, Grant, Scope, ToolName};
use crate::ids::{ApprovalId, ProjectId, RunId};

use super::domain::{Outcome, RunCall, RunState, ToolCallView, Work};

/// A new run, before it is stored.
pub struct NewRun<'a> {
    pub tool: &'a ToolName,
    pub input: &'a Value,
    pub endpoint: &'a Endpoint,
    pub state: RunState,
}

/// How a run ended, as `sandbox` reported it.
pub struct Finish<'a> {
    pub outcome: Outcome,
    pub output: &'a str,
    pub startup_micros: u64,
}

pub trait RunStore: Sync {
    fn create(
        &self,
        project: &ProjectId,
        run: NewRun<'_>,
    ) -> impl Future<Output = Result<RunId, StoreError>> + Send;

    /// Moves a run from `from` to `to`; false when it was not in `from`.
    fn transition(
        &self,
        project: &ProjectId,
        run: &RunId,
        from: RunState,
        to: RunState,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// Takes one queued run, marks it running, and returns it; no other caller gets it.
    fn claim(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<Work>, StoreError>> + Send;

    /// Stores the result of a running run; false when it was not running.
    fn finish(
        &self,
        project: &ProjectId,
        run: &RunId,
        finish: Finish<'_>,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn read(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<ToolCallView>, StoreError>> + Send;

    /// The tool and the exact endpoint of a run that is running, if it is.
    fn running_endpoint(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<(ToolName, Endpoint)>, StoreError>> + Send;

    /// The tool and the endpoint of a run, and whether it ended, if it exists.
    fn call_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<RunCall>, StoreError>> + Send;

    /// Fails each run that waits or is queued and that `scope` covers, with `reason` as its
    /// output; their ids.
    fn fail_unstarted(
        &self,
        project: &ProjectId,
        scope: &Scope,
        reason: &str,
    ) -> impl Future<Output = Result<Vec<RunId>, StoreError>> + Send;
}

/// Governance's decision on a tool call, and the approval of its exact effect.
pub trait Governor: Sync {
    fn decide(
        &self,
        project: &ProjectId,
        tool: &ToolName,
    ) -> impl Future<Output = Result<Grant, DecideError>> + Send;

    fn open_approval(
        &self,
        project: &ProjectId,
        run: &RunId,
        effect: &Value,
    ) -> impl Future<Output = Result<ApprovalId, StoreError>> + Send;
}

/// Records how a run ended.
pub trait RunRecorder: Sync {
    fn record_finished(
        &self,
        project: &ProjectId,
        run: &RunId,
        outcome: Outcome,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}
