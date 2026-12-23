//! What the record needs from outside: where entries are kept, a run's tool, person and steps,
//! whether its tool uses an endpoint, a Grant and a connector's credential allow it, for a model
//! call, the session's turn, the newest version's agent and the provider's key, and where the
//! usage each entry records is metered.

use std::future::Future;
use std::pin::Pin;

use protocol::{ModelProvider, Usage};

use crate::database::{StoreError, Work};
use crate::governance::{Called, Endpoint, Standing, ToolName};
use crate::ids::{
    AgentSessionId, ApprovalId, OperatorId, PersonId, ProjectId, RevocationId, RunId, StepId,
    VersionId,
};
use crate::metering::Execution;
use crate::runs::{RunCall, Sent, Step, StepState};

use super::domain::{EntryKind, KeptStep, ModelCall, SessionStep};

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
    /// The operator who acted, for what an operator did; never a person.
    pub operator: Option<&'a OperatorId>,
    /// The version it is about.
    pub version: Option<&'a VersionId>,
    /// The revocation it is about, or that caused a refusal.
    pub revocation: Option<&'a RevocationId>,
    pub kind: EntryKind,
    pub endpoint: Option<&'a Endpoint>,
    /// The call's sequence within its run.
    pub sequence: Option<i32>,
    /// The step of its run the call is.
    pub step: Option<&'a StepId>,
    /// The model call it is about.
    pub model: Option<&'a ModelCall>,
    /// Why a model's answer ended.
    pub finish: Option<&'a str>,
    pub outcome: Option<&'a str>,
    pub content: Option<&'a str>,
    /// The person who asked: for an approval, the call it let out, a model call, and a run's start
    /// and each of its attempts.
    pub asked: Option<&'a PersonId>,
    /// The person who approved, for an approval and the call it let out.
    pub approved_by: Option<&'a PersonId>,
    /// The version of the tree an approval was answered in, and the node answered with.
    pub tree: Option<(u32, &'a str)>,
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

    /// A work of `project`, for a model call's outcome to be recorded in.
    fn begin(&self, project: &ProjectId) -> impl Future<Output = Result<Work, StoreError>> + Send;

    /// A work of `project` that holds the model provider `name`'s calls shared, for a model call to
    /// be recorded in.
    fn hold_model(
        &self,
        project: &ProjectId,
        name: &str,
    ) -> impl Future<Output = Result<Work, StoreError>> + Send;

    /// Appends, as part of `work`, an entry only if none it would repeat is recorded: an external
    /// call of a sequence its run recorded, a refusal of a call its run's revocation refused
    /// already, or an outcome of a model call or of a step that has one. Its id, or `None` when
    /// such an entry is recorded already.
    fn append_once(
        &self,
        work: &mut Work,
        project: &ProjectId,
        entry: NewEntry<'_>,
    ) -> impl Future<Output = Result<Option<i64>, StoreError>> + Send;

    /// The run, the step and the sequence of the external call recorded as the entry `entry`, read
    /// as part of `work`.
    fn external_call(
        &self,
        work: &mut Work,
        entry: i64,
    ) -> impl Future<Output = Result<Option<(RunId, StepId, i32)>, StoreError>> + Send;

    /// The content of the answer recorded for `step`, read as part of `work`.
    fn step_answer(
        &self,
        work: &mut Work,
        step: &StepId,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;

    /// Appends an entry marking the call recorded as the entry `call` uncertain, with its run,
    /// where it went and its sequence.
    fn append_uncertain(
        &self,
        project: &ProjectId,
        call: i64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Whether a model call of `session`'s `step` is recorded, read as part of `work`.
    fn model_call_recorded(
        &self,
        work: &mut Work,
        session: &AgentSessionId,
        step: &SessionStep,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// The model call recorded as the entry `entry`, read as part of `work`.
    fn model_call(
        &self,
        work: &mut Work,
        entry: i64,
    ) -> impl Future<Output = Result<Option<ModelCall>, StoreError>> + Send;

    /// Each model call recorded through `provider`'s name and kind before `revocation` was, with no
    /// outcome yet, and whether it was recorded more than `seconds` ago.
    fn open_model_calls(
        &self,
        project: &ProjectId,
        through: (&ModelProvider, &RevocationId),
        seconds: u32,
    ) -> impl Future<Output = Result<Vec<(ModelCall, bool)>, StoreError>> + Send;

    /// A work of `project` that holds `person`'s refusals alone, so their count and their entry
    /// are one step and the cap holds however many come at once, with how many refusals of theirs,
    /// of approvals, tool calls and sessions, were appended in the last `seconds`.
    fn hold_refusals(
        &self,
        whose: (&ProjectId, &PersonId),
        seconds: u32,
    ) -> impl Future<Output = Result<(Work, u32), StoreError>> + Send;

    /// How many entries of `kind` about `person` were appended in the last `seconds`.
    fn count_about(
        &self,
        project: &ProjectId,
        kind: EntryKind,
        person: Vouched<'_>,
        seconds: u32,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    /// Each call recorded through a connector before a revocation was, `through` naming both,
    /// with whether it was recorded more than `seconds` ago and whether it has its outcome since:
    /// answered, or marked uncertain.
    fn calls(
        &self,
        project: &ProjectId,
        through: (&str, &RevocationId),
        seconds: u32,
    ) -> impl Future<Output = Result<Vec<RecordedCall>, StoreError>> + Send;
}

/// A session's model steps, as the record keeps them.
pub trait SessionSteps: Sync {
    /// Every model step of `session` whose session step starts with `prefix`, in the order they
    /// were recorded, with whether each is older than `seconds`.
    fn session_steps(
        &self,
        project: &ProjectId,
        steps: (&AgentSessionId, &str),
        seconds: u32,
    ) -> impl Future<Output = Result<Vec<KeptStep>, StoreError>> + Send;
}

/// A call as recorded: its entry, its run, where it went, whether it is older than a call may
/// take, and whether it has its outcome already, answered or marked uncertain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedCall {
    pub entry: i64,
    pub run: RunId,
    pub sent: Sent,
    pub old: bool,
    pub ended: bool,
}

/// What a run calls: its tool while it is running, whether it ended, and its steps, which the
/// record reads and marks as part of the work it records a call or its outcome in.
pub trait RunCheck: Sync {
    fn running_tool(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<ToolName>, StoreError>> + Send;

    fn call_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<RunCall>, StoreError>> + Send;

    /// The person `run` acts for, if it names one.
    fn person(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<PersonId>, StoreError>> + Send;

    /// The person `run` acts for, if it names one, read as part of `work`.
    fn person_in(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Option<PersonId>, StoreError>> + Send;

    /// The step `step` of `run`, read as part of `work`.
    fn step(
        &self,
        work: &mut Work,
        of: (&RunId, &StepId),
    ) -> impl Future<Output = Result<Option<Step>, StoreError>> + Send;

    /// Moves `step` from one state to another, as part of `work`; false when it was not in the
    /// first.
    fn mark(
        &self,
        work: &mut Work,
        step: &StepId,
        moved: (StepState, StepState),
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

/// Governance's answer on a tool's use of an endpoint and its Grant, and credentials' on a
/// connector's credential, each read as part of the work the call is recorded in.
pub trait Allowance: Sync {
    /// The endpoint `name` of `connector` as `tool` uses it, with its effect, the facts it
    /// declares in the body, and where its Grant stands; `None` when the tool does not use it.
    fn called(
        &self,
        work: &mut Work,
        tool: &ToolName,
        named: (&str, &str),
    ) -> impl Future<Output = Result<Option<Called>, StoreError>> + Send;

    fn credential(
        &self,
        work: &mut Work,
        connector: &str,
    ) -> impl Future<Output = Result<Standing, StoreError>> + Send;

    /// Where `provider`'s key stands for its name and kind.
    fn model_key(
        &self,
        work: &mut Work,
        provider: &ModelProvider,
    ) -> impl Future<Output = Result<Standing, StoreError>> + Send;

    /// Who approved the approval `approval`, with which node of which version of its tree, if it
    /// was approved, read as part of `work`.
    fn approved(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
    ) -> impl Future<Output = Result<Option<(PersonId, u32, String)>, StoreError>> + Send;
}

/// The newest version's agents, as deploys keeps them.
pub trait Agents: Sync {
    /// The provider and the model's id the agent `name` of the project's newest version runs on.
    fn newest(
        &self,
        project: &ProjectId,
        name: &str,
    ) -> impl Future<Output = Result<Option<(ModelProvider, String)>, StoreError>> + Send;
}

/// The entry usage is metered against, and the person who asked for what it records, if one is
/// known.
pub type Metered<'a> = (i64, Option<&'a PersonId>);

/// Where usage is metered, each in the work of the entry it is metered against.
pub trait Meter: Sync {
    /// A model call's tokens, against its outcome's entry.
    fn model_tokens(
        &self,
        work: &mut Work,
        project: &ProjectId,
        metered: Metered<'_>,
        usage: &Usage,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// One execution, against the entry that records it once.
    fn execution(
        &self,
        work: &mut Work,
        project: &ProjectId,
        metered: Metered<'_>,
        executed: Execution,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The compute of a run's attempt that spent `run_micros` in `sandbox`, against the entry of
    /// how it ended.
    fn compute(
        &self,
        work: &mut Work,
        project: &ProjectId,
        metered: Metered<'_>,
        run_micros: u64,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// What a turn's port answers: a future that may borrow the work it is part of.
pub type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, StoreError>> + Send + 'a>>;

/// Sessions' turns, which the agent loop keeps. The composition root chooses whose, so it is a
/// trait object.
pub trait Turns: Send + Sync {
    /// The model step under way in a running turn of `session`, with the agent it asks, read as
    /// part of `work`, which holds the session's row until it ends.
    fn current_model_step<'a>(
        &'a self,
        work: &'a mut Work,
        project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> Pending<'a, Option<(SessionStep, String)>>;

    /// The person `session` belongs to, read as part of `work`, whom its model calls act for.
    fn person<'a>(
        &'a self,
        work: &'a mut Work,
        project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> Pending<'a, Option<PersonId>>;

    /// Holds `session`'s row as part of `work` until it ends, whatever its state.
    fn hold<'a>(
        &'a self,
        work: &'a mut Work,
        project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> Pending<'a, ()>;

    /// Queues `session`'s turn again, as part of `work`, once a model call of it has its outcome.
    fn requeue<'a>(
        &'a self,
        work: &'a mut Work,
        project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> Pending<'a, ()>;
}
