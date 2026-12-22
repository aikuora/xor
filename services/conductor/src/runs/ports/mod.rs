//! What runs need from outside: where runs are kept, governance's decision, what decides each call
//! a run asks for, the record, and the sessions a run's end moves.

use std::future::Future;
use std::pin::Pin;

use serde_json::Value;

use crate::database::{StoreError, Work};
use crate::governance::{DecideError, Grant, ToolName};
use crate::ids::{AgentSessionId, ApprovalId, ProjectId, RunId};

use super::domain::{
    CallFacts, Ended, Outcome, Refusal, RunCall, RunState, SessionRun, ToolCallView,
    Work as RunWork,
};

/// A new run, before it is stored, and the session step that asked for it, if one did.
pub struct NewRun<'a> {
    pub tool: &'a ToolName,
    pub input: &'a Value,
    pub state: RunState,
    pub session: Option<(&'a AgentSessionId, &'a str)>,
}

/// How a run ended, as `sandbox` reported it.
pub struct Finish<'a> {
    pub outcome: Outcome,
    pub output: &'a str,
    pub startup_micros: u64,
}

pub trait RunStore: Sync {
    /// A work of `project`, for a run's end to commit with what it moves.
    fn begin(&self, project: &ProjectId) -> impl Future<Output = Result<Work, StoreError>> + Send;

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
    ) -> impl Future<Output = Result<Option<RunWork>, StoreError>> + Send;

    /// Stores, as part of `work`, the result of a running run; `None` when it was not running.
    fn finish(
        &self,
        work: &mut Work,
        ids: (&ProjectId, &RunId),
        finish: Finish<'_>,
    ) -> impl Future<Output = Result<Option<Ended>, StoreError>> + Send;

    fn read(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<ToolCallView>, StoreError>> + Send;

    /// The run the session step `step` of `session` started, if one did.
    fn of_session_step(
        &self,
        project: &ProjectId,
        step: (&AgentSessionId, &str),
    ) -> impl Future<Output = Result<Option<SessionRun>, StoreError>> + Send;

    /// Every run a step of `session` started, oldest first.
    fn of_session(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> impl Future<Output = Result<Vec<SessionRun>, StoreError>> + Send;

    /// The tool of a run that is running, if it is.
    fn running_tool(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<ToolName>, StoreError>> + Send;

    /// The tool of a run, and whether it ended, if it exists.
    fn call_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<RunCall>, StoreError>> + Send;

    /// Fails, as part of `work`, each run of one of `tools` that waits or is queued, with
    /// `reason` as its output; the runs it failed.
    fn fail_unstarted(
        &self,
        work: &mut Work,
        failing: (&ProjectId, &[ToolName]),
        reason: &str,
    ) -> impl Future<Output = Result<Vec<Ended>, StoreError>> + Send;
}

/// Governance's decision on a tool call, and the approval of its exact effect.
pub trait Governor: Sync {
    /// The Grant of each endpoint the tool uses, every one of which applies.
    fn decide(
        &self,
        project: &ProjectId,
        tool: &ToolName,
    ) -> impl Future<Output = Result<Vec<Grant>, DecideError>> + Send;

    fn open_approval(
        &self,
        project: &ProjectId,
        run: &RunId,
        effect: &Value,
    ) -> impl Future<Output = Result<ApprovalId, StoreError>> + Send;

    /// The approval opened for `run`, if one was.
    fn approval_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<ApprovalId>, StoreError>> + Send;
}

/// What decides a call a run asks for, as the record reads it before it records one.
pub trait CallChecks: Sync {
    /// The facts of `run`'s call of the endpoint `name` of `connector` by `tool`; `None` when the
    /// tool does not use it.
    fn facts(
        &self,
        asked: (&ProjectId, &RunId, &ToolName),
        named: (&str, &str),
    ) -> impl Future<Output = Result<Option<CallFacts>, StoreError>> + Send;

    /// Records that `run`'s call of `sequence`, which `facts` decided, was refused for `refusal`,
    /// as the record records a refusal a revocation caused; once, however often it is asked again.
    fn refused(
        &self,
        ids: (&ProjectId, &RunId),
        sequence: u32,
        judged: (&CallFacts, Refusal),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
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

/// What a session's port answers: a future that may borrow the work it is part of.
pub type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, StoreError>> + Send + 'a>>;

/// The sessions whose steps start runs, which the agent loop keeps. The composition root chooses
/// whose, so it is a trait object.
pub trait Sessions: Send + Sync {
    /// Tells `session` that the run its step `step` started ended, as part of `work`, so the
    /// session's turn is queued with it.
    fn run_ended<'a>(
        &'a self,
        work: &'a mut Work,
        project: &'a ProjectId,
        step: (&'a AgentSessionId, &'a str),
    ) -> Pending<'a, ()>;
}
