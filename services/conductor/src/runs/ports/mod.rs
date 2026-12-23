//! What runs need from outside: where runs and their steps are kept, governance's decision and the
//! approval of a step, the component a run's version keeps, what decides each call a run asks for
//! and the answers its steps got, the record, and the sessions a run's waits and end move.

use std::future::Future;
use std::pin::Pin;

use serde_json::Value;

use crate::database::{StoreError, Work};
use crate::governance::{DecideError, Decided, Endpoint, Opened, Opening, ToolName};
use crate::identity::{ActingError, Caller};
use crate::ids::{AgentSessionId, ApprovalId, PersonId, ProjectId, RunId, StepId, VersionId};
use crate::trees::InterfaceTree;

use super::domain::{
    CallFacts, Ended, Held, Outcome, Refusal, RunCall, RunState, SessionRun, Step, StepDecision,
    StepState, Steps, ToolCallView, Work as RunWork,
};

/// A new run, before it is stored: the person it acts for, its version, and the session step that
/// asked for it, if one did. It is queued at once.
pub struct NewRun<'a> {
    pub person: &'a PersonId,
    pub tool: &'a ToolName,
    pub input: &'a Value,
    pub version: Option<&'a VersionId>,
    pub session: Option<(&'a AgentSessionId, &'a str)>,
}

/// A new step of a run, before it is saved.
pub struct NewStep<'a> {
    pub run: &'a RunId,
    pub sequence: u32,
    pub endpoint: &'a Endpoint,
    pub facts: &'a str,
    pub decision: StepDecision,
}

/// How a run's attempt ended, as `sandbox` reported it, and its time in `sandbox`.
pub struct Finish<'a> {
    pub outcome: Outcome,
    pub output: &'a str,
    pub startup_micros: u64,
    pub run_micros: u64,
}

pub trait RunStore: Sync {
    /// A work of `project`, for what commits together.
    fn begin(&self, project: &ProjectId) -> impl Future<Output = Result<Work, StoreError>> + Send;

    /// Stores a queued run as part of `work`.
    fn create(
        &self,
        work: &mut Work,
        project: &ProjectId,
        run: NewRun<'_>,
    ) -> impl Future<Output = Result<RunId, StoreError>> + Send;

    /// Takes one queued run, marks it running as part of `work`, and returns it with the person
    /// it acts for; no other caller gets it.
    fn claim(
        &self,
        work: &mut Work,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<(RunWork, Option<PersonId>)>, StoreError>> + Send;

    /// Holds `run`'s row until `work` ends, if it is running: what its calls are decided with.
    fn hold_running(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<Held>, StoreError>> + Send;

    /// The person `run` acts for, if it names one, read as part of `work` without holding the run.
    fn person_in(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<PersonId>, StoreError>> + Send;

    /// Holds `run`'s row until `work` ends, whatever its state: its state and its person.
    fn hold(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<(RunState, Option<PersonId>)>, StoreError>> + Send;

    /// Moves `run` from one state to another, as part of `work`, adding `run_micros` to its time
    /// in `sandbox`; false when it was not in the first.
    fn transition(
        &self,
        work: &mut Work,
        run: &RunId,
        moved: (RunState, RunState),
        run_micros: u64,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// Ends, as part of `work`, `run` in the state `from` as `to`, with `output` as its output,
    /// adding `run_micros` to its time in `sandbox`; `None` when it was not in `from`.
    fn end(
        &self,
        work: &mut Work,
        ids: (&ProjectId, &RunId),
        moved: (RunState, RunState),
        ended: (&str, u64),
    ) -> impl Future<Output = Result<Option<Ended>, StoreError>> + Send;

    /// Stores, as part of `work`, the end of a running run; `None` when it was not running.
    fn finish(
        &self,
        work: &mut Work,
        ids: (&ProjectId, &RunId),
        finish: Finish<'_>,
    ) -> impl Future<Output = Result<Option<Ended>, StoreError>> + Send;

    /// What `run` saved as its call of `sequence` is decided, read as part of `work`.
    fn step_at(
        &self,
        work: &mut Work,
        run: &RunId,
        sequence: u32,
    ) -> impl Future<Output = Result<Steps, StoreError>> + Send;

    /// The step `step` of `run`, read as part of `work`.
    fn step(
        &self,
        work: &mut Work,
        run: &RunId,
        step: &StepId,
    ) -> impl Future<Output = Result<Option<Step>, StoreError>> + Send;

    /// The step of `run` that was made to wait for its approval and has not been sent, read as
    /// part of `work`: the one its attempt ended waiting for.
    fn waited_on(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<Step>, StoreError>> + Send;

    /// Saves, as part of `work`, a new step of its run, where its decision starts it.
    fn save_step(
        &self,
        work: &mut Work,
        project: &ProjectId,
        step: NewStep<'_>,
    ) -> impl Future<Output = Result<StepId, StoreError>> + Send;

    /// Notes, as part of `work`, the approval `step` waits for.
    fn wait_for(
        &self,
        work: &mut Work,
        step: &StepId,
        approval: &ApprovalId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Moves `step` from one state to another, as part of `work`; false when it was not in the
    /// first.
    fn move_step(
        &self,
        work: &mut Work,
        step: &StepId,
        moved: (StepState, StepState),
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// The run, as part of `work`.
    fn read(
        &self,
        work: &mut Work,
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

/// Governance's decision on a tool call, and the approval of a step's exact effect, shown in its
/// interface tree.
pub trait Governor: Sync {
    /// The Grant of each endpoint the tool uses, every one of which applies, and the version they
    /// were decided by.
    fn decide(
        &self,
        project: &ProjectId,
        tool: &ToolName,
    ) -> impl Future<Output = Result<Decided, DecideError>> + Send;

    /// Opens, as part of `work`, the approval of the step `opening` names, and shows its tree.
    fn open_approval(
        &self,
        work: &mut Work,
        project: &ProjectId,
        opening: Opening<'_>,
    ) -> impl Future<Output = Result<Opened, StoreError>> + Send;

    /// Records, as part of `work`, that the approval of `run`'s step `step` opened and waits for
    /// `person`, who asked: the last thing its transaction writes.
    fn record_opened(
        &self,
        work: &mut Work,
        project: &ProjectId,
        opened: (&RunId, &StepId, Option<&PersonId>),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Cancels, as part of `work`, the pending approvals of `runs`, which a revocation failed.
    fn cancel_approvals(
        &self,
        work: &mut Work,
        runs: &[RunId],
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// What decides a call a run asks for, as the record reads it before it records one, and the
/// answers the record saved for a run's steps.
pub trait CallChecks: Sync {
    /// The facts of `run`'s call of the endpoint `name` of `connector` by `tool`; `None` when the
    /// tool does not use it.
    fn facts(
        &self,
        asked: (&ProjectId, &RunId, &ToolName),
        named: (&str, &str),
    ) -> impl Future<Output = Result<Option<CallFacts>, StoreError>> + Send;

    /// Records that `run`'s call of `sequence`, which `facts` decided, was refused for `refusal`,
    /// as the record records a refusal: one a revocation caused once, however often it is asked
    /// again, and any other with the person the run acts for, within the record's cap.
    fn refused(
        &self,
        ids: (&ProjectId, &RunId),
        sequence: u32,
        judged: (&CallFacts, Refusal),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records that `run`'s call was refused for `reason` before it was decided as a step, with the
    /// person the run acts for, within the record's cap; a run that acts for no one records
    /// nothing.
    fn refused_call(
        &self,
        ids: (&ProjectId, &RunId),
        reason: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The answer the record saved for `step`, read as part of `work`: its status and body.
    fn answer(
        &self,
        work: &mut Work,
        step: &StepId,
    ) -> impl Future<Output = Result<Option<protocol::Answer>, StoreError>> + Send;
}

/// Deploys' answer on the component a version's build kept.
pub trait Components: Sync {
    /// The SHA-256 of the component `version`'s build kept, in lowercase hexadecimal, read as part
    /// of `work`; `None` when it kept none.
    fn component_sha256(
        &self,
        work: &mut Work,
        version: &VersionId,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;
}

/// A run, and the person it acts for, whom its usage is metered for.
pub type Acting<'a> = (&'a RunId, Option<&'a PersonId>);

/// Records a run's first start and how each of its attempts ended, each with what it meters, and
/// each refused tool call of a known person.
pub trait RunRecorder: Sync {
    /// Records, as part of `work`, that the run started, once however often it is handed out,
    /// counting its tool call then.
    fn record_started(
        &self,
        work: &mut Work,
        project: &ProjectId,
        started: Acting<'_>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records, as part of `work`, how one attempt of the run ended, as the state its outcome
    /// gives the run, with the `run_micros` it spent in `sandbox` as its compute.
    fn record_attempt(
        &self,
        work: &mut Work,
        project: &ProjectId,
        attempt: Acting<'_>,
        ended: (RunState, u64),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records that `person`'s tool call was refused for `reason`, unless they had as many
    /// refusals recorded as the record keeps per person within its period.
    fn record_refused(
        &self,
        project: &ProjectId,
        person: &PersonId,
        reason: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records that the tool call `caller` asked for or read was refused for `reason`, as
    /// `record_refused` does, once their platform token still counts.
    fn record_caller_refused(
        &self,
        caller: &impl Caller,
        reason: &str,
    ) -> impl Future<Output = Result<(), ActingError>> + Send;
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

    /// Tells `session`, as part of `work`, that the call of `sequence` of the run its step `step`
    /// started waits for `approval`, shown in `tree`, once for each such call.
    fn run_waits<'a>(
        &'a self,
        work: &'a mut Work,
        project: &'a ProjectId,
        step: (&'a AgentSessionId, &'a str),
        waits: (u32, &'a ApprovalId, &'a InterfaceTree),
    ) -> Pending<'a, ()>;
}
