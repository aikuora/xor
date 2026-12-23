//! What the agent loop needs from outside: where sessions, their events and their turns' leases
//! are kept, where live text goes, the newest version's agents, the provider's key, the record of
//! model steps, the tool calls of runs, `egress`'s model calls, and a clock to wait on.

use std::future::Future;

use protocol::{ModelCallRequest, ModelClaims, ModelLine, ModelProvider, Tool};
use serde_json::Value;

use crate::database::{StoreError, Work};
use crate::identity::{ActingError, Caller};
use crate::ids::{AgentSessionId, PersonId, ProjectId};

use super::domain::{AgentSpec, Event, Kept, KeptAttempt, ModelStep, SessionState, ToolStep};

/// A turn held under a lease: its project, its session, and the lease that fences its writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    pub project: ProjectId,
    pub session: AgentSessionId,
    pub lease: i64,
}

/// A session as its routes read it, with the person who started it, if one did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionView {
    pub id: AgentSessionId,
    pub person: Option<PersonId>,
    pub agent: String,
    pub state: SessionState,
    pub last_seq: i64,
    pub created_at: String,
}

/// What became of a message sent to a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Posted {
    /// Kept as this event, now or when its id was first sent.
    Kept(i64),
    /// Refused: a turn is under way, and the message's id is new.
    Busy,
    NoSession,
}

/// The turn a lease holds, as it stands: its agent, number, the tools it offers once fixed, the
/// model step it asks and whether its text was shown, how often it was taken up after a lease ran
/// out, and the seconds it has taken, not counting its waits for runs.
#[derive(Debug, Clone, PartialEq)]
pub struct TurnState {
    pub agent: String,
    pub turn: u32,
    pub offered: Option<Vec<Tool>>,
    pub model_step: Option<String>,
    pub shown: bool,
    pub abandoned: u32,
    pub elapsed_seconds: u64,
}

/// Why a turn stopped going on in this replica without ending.
#[derive(Debug, thiserror::Error)]
pub enum TurnError {
    #[error("the turn's lease was lost to another replica")]
    Lost,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Sessions, their events and their turns' leases.
pub trait SessionStore: Sync {
    /// A work of `project`, for what a session's route reads and writes.
    fn begin(&self, project: &ProjectId) -> impl Future<Output = Result<Work, StoreError>> + Send;

    /// Opens a session of `person` with `agent`, as part of `work`.
    fn open(
        &self,
        work: &mut Work,
        project: &ProjectId,
        agent: &str,
        person: &PersonId,
    ) -> impl Future<Output = Result<AgentSessionId, StoreError>> + Send;

    fn read(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> impl Future<Output = Result<Option<SessionView>, StoreError>> + Send;

    /// The session, as part of `work`.
    fn read_in(
        &self,
        work: &mut Work,
        session: &AgentSessionId,
    ) -> impl Future<Output = Result<Option<SessionView>, StoreError>> + Send;

    /// Keeps the message `id` with `text` and queues its turn, as part of `work`, unless its id was
    /// sent before, which answers the event it was kept as, or a turn is under way.
    fn post(
        &self,
        work: &mut Work,
        project: &ProjectId,
        session: &AgentSessionId,
        message: (&str, &str),
    ) -> impl Future<Output = Result<Posted, StoreError>> + Send;

    /// The events after `after`, at most `limit`, in order, as part of `work`.
    fn events(
        &self,
        work: &mut Work,
        session: &AgentSessionId,
        page: (i64, u32),
    ) -> impl Future<Output = Result<Vec<Kept>, StoreError>> + Send;

    /// The project's newest sessions, newest first.
    fn recent(
        &self,
        project: &ProjectId,
        limit: u32,
    ) -> impl Future<Output = Result<Vec<SessionView>, StoreError>> + Send;

    /// Every event of the session, in order.
    fn history(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> impl Future<Output = Result<Vec<Kept>, StoreError>> + Send;

    /// Each tool call of the session as its events keep it, without its input or output.
    fn tool_steps(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> impl Future<Output = Result<Vec<ToolTrace>, StoreError>> + Send;
}

/// Sessions' turns: taking one under a lease, and every write a holder makes, each fenced by its
/// lease, so a holder that lost it writes nothing.
pub trait TurnStore: Sync {
    /// The projects with a working turn, queued, held or abandoned.
    fn projects_with_turns(
        &self,
    ) -> impl Future<Output = Result<Vec<ProjectId>, StoreError>> + Send;

    /// Takes one queued or abandoned turn of `project` under a new lease; no other replica gets it.
    fn claim(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<Held>, StoreError>> + Send;

    /// Renews the lease; false once it was lost.
    fn renew(&self, held: &Held) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn turn(&self, held: &Held) -> impl Future<Output = Result<TurnState, TurnError>> + Send;

    /// Fixes the tools the turn offers.
    fn offer(
        &self,
        held: &Held,
        tools: &[Tool],
    ) -> impl Future<Output = Result<(), TurnError>> + Send;

    /// Keeps `event` of the turn `turn` once by its origin; a second time keeps nothing.
    fn append(
        &self,
        held: &Held,
        event_of: (u32, &str),
        event: &Event,
    ) -> impl Future<Output = Result<(), TurnError>> + Send;

    /// Makes `step` the model step the turn asks, none of its text shown yet.
    fn ask_as(
        &self,
        held: &Held,
        step: &ModelStep,
    ) -> impl Future<Output = Result<(), TurnError>> + Send;

    /// Notes that text of the model step the turn asks was shown.
    fn shown(&self, held: &Held) -> impl Future<Output = Result<(), TurnError>> + Send;

    /// Lets the turn go to wait for the run `step` started, unless that run already ended; true
    /// once it was let go.
    fn release(
        &self,
        held: &Held,
        step: &ToolStep,
    ) -> impl Future<Output = Result<bool, TurnError>> + Send;

    /// Lets the turn go until a model call's outcome comes, which queues it again, or until it can
    /// no longer come, `seconds` on.
    fn await_outcome(
        &self,
        held: &Held,
        seconds: u32,
    ) -> impl Future<Output = Result<(), TurnError>> + Send;

    /// Queues again at once the turn let go under `held`'s lease, unless it was taken up since.
    fn queue_again(&self, held: &Held) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Ends the turn `turn` with `event`, its last, and lets the session go idle.
    fn end(
        &self,
        held: &Held,
        turn: u32,
        event: &Event,
    ) -> impl Future<Output = Result<(), TurnError>> + Send;
}

/// Where live text goes, to every replica's streams of the session.
pub trait Live: Sync {
    fn publish(
        &self,
        held: &Held,
        piece: (&ModelStep, &str),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// The record of each refusal of a session's route whose person is known.
pub trait Refusals: Sync {
    /// Records that `caller`'s request was refused for `reason`, once their platform token still
    /// counts, unless they had as many refusals recorded as the record keeps per person within its
    /// period.
    fn record_refused(
        &self,
        caller: &impl Caller,
        reason: &str,
    ) -> impl Future<Output = Result<(), ActingError>> + Send;
}

/// The newest version's agents.
pub trait Deployed: Sync {
    fn agent(
        &self,
        project: &ProjectId,
        name: &str,
    ) -> impl Future<Output = Result<Option<AgentSpec>, StoreError>> + Send;
}

/// Where a provider's key stands for its name and kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Live,
    Revoked,
    Missing,
}

pub trait Keys: Sync {
    fn model_key(
        &self,
        project: &ProjectId,
        provider: &ModelProvider,
    ) -> impl Future<Output = Result<KeyState, StoreError>> + Send;
}

/// The record's model steps of a session.
pub trait Steps: Sync {
    /// Every attempt of the turn `turn`, in the order the record kept them.
    fn attempts(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
        turn: u32,
    ) -> impl Future<Output = Result<Vec<(ModelStep, KeptAttempt)>, StoreError>> + Send;

    /// Marks `step` uncertain once `egress` can no longer post its outcome; false when it got one.
    fn lose(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
        step: &ModelStep,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

/// Where a session step's tool call stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolRun {
    /// Its run is queued, running, or waits for a call's approval.
    Going,
    Ended {
        succeeded: bool,
        output: Option<String>,
    },
    /// The person who asked rejected a call of its run, so nothing was sent.
    Rejected,
    /// A call's approval expired before the person who asked answered it, so nothing was sent.
    Expired,
}

/// Tool calls, through the same path as any other: governance's Grant and approval, then a run.
pub trait Tools: Sync {
    /// Asks for the tool call the session step `step` makes, once, for the person of its session,
    /// never for the agent or the model; `None` when no Grant applies or the session has no person.
    fn request(
        &self,
        project: &ProjectId,
        call: (&str, &Value),
        step: (&AgentSessionId, &ToolStep),
    ) -> impl Future<Output = Result<Option<ToolRun>, StoreError>> + Send;
}

/// Why `egress` did not send a model call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskError {
    /// The record refused it, and keeps why.
    Refused,
    /// `egress` has no address for the provider's kind.
    NoAddress,
    /// The call is not of the contract's form.
    Invalid,
    /// The call is over the size `egress` takes.
    TooLarge,
    /// `egress` could not be reached, or could not reach the record.
    Unavailable,
}

/// The lines of a model call's answer as they come.
pub trait Lines: Send {
    /// The lines that came together, or `None` once the answer ended or broke.
    fn next(&mut self) -> impl Future<Output = Option<Vec<ModelLine>>> + Send;
}

/// `egress`'s model calls.
pub trait Models: Sync {
    type Lines: Lines;

    /// How long after a model call is recorded `egress` may still post its outcome, in seconds.
    fn outcome_seconds(&self) -> u32;

    /// The request conductor signs for the model call `claims` names in `project`, which `egress`
    /// checks before the call leaves.
    fn sign(&self, project: &ProjectId, claims: ModelClaims) -> Result<String, AskError>;

    fn ask(
        &self,
        request: &ModelCallRequest,
    ) -> impl Future<Output = Result<Self::Lines, AskError>> + Send;
}

/// A model step as the trace shows it: never its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelTrace {
    pub step: String,
    /// `open`, `answered`, `failed`, `uncertain` or `refused`.
    pub state: &'static str,
    pub start: String,
    pub duration_ms: Option<i64>,
    pub provider: ModelProvider,
    pub model: String,
    /// The tokens metered for it, by kind.
    pub tokens: Vec<(String, i64)>,
    pub finish: Option<String>,
    /// The failure's code, or why the record refused it.
    pub error_code: Option<String>,
}

/// A tool call as the trace shows it: never its input or output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolTrace {
    pub step: String,
    pub tool: String,
    /// `called`, `waiting`, `succeeded` or `failed`.
    pub state: String,
    pub start: String,
    pub duration_ms: Option<i64>,
    pub error_code: Option<String>,
}

/// What the trace reads of the other modules: the record's model steps with what metering keeps
/// of them, and the state of each run a step started.
pub trait Traces: Sync {
    fn model_steps(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> impl Future<Output = Result<Vec<ModelTrace>, StoreError>> + Send;

    /// Each run a step of the session started, by its session step, with its state.
    fn run_states(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> impl Future<Output = Result<Vec<(String, &'static str)>, StoreError>> + Send;
}

/// What a turn waits on.
pub trait Clock: Sync {
    fn sleep(&self, seconds: u32) -> impl Future<Output = ()> + Send;
}
