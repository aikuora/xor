//! What the record needs from outside: where entries are kept, a run's tool, whether its tool uses
//! an endpoint, a Grant and a connector's credential allow it, and, for a model call, the session's turn, the newest
//! version's agent, the provider's key and where its usage is metered.

use std::future::Future;
use std::pin::Pin;

use protocol::{ModelProvider, Usage};

use crate::database::{StoreError, Work};
use crate::governance::{Endpoint, Standing, ToolName};
use crate::ids::{AgentSessionId, PersonId, ProjectId, RevocationId, RunId};
use crate::runs::{RunCall, Sent};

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
    /// The revocation it is about, or that caused a refusal.
    pub revocation: Option<&'a RevocationId>,
    pub kind: EntryKind,
    pub endpoint: Option<&'a Endpoint>,
    /// The call's sequence within its run.
    pub sequence: Option<i32>,
    /// The model call it is about.
    pub model: Option<&'a ModelCall>,
    /// Why a model's answer ended.
    pub finish: Option<&'a str>,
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
    /// already, or an outcome of a model call that has one. Its id, or
    /// `None` when such an entry is recorded already.
    fn append_once(
        &self,
        work: &mut Work,
        project: &ProjectId,
        entry: NewEntry<'_>,
    ) -> impl Future<Output = Result<Option<i64>, StoreError>> + Send;

    /// Every call of `run` recorded so far, read as part of `work`.
    fn sent(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> impl Future<Output = Result<Vec<Sent>, StoreError>> + Send;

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
/// take, and whether it was already marked uncertain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecordedCall {
    pub entry: i64,
    pub run: RunId,
    pub sent: Sent,
    pub old: bool,
    pub uncertain: bool,
}

/// What a run calls: its tool while it is running, and whether it ended.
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
}

/// Governance's answer on a tool's use of an endpoint and its Grant, and credentials' on a
/// connector's credential, each read as part of the work the call is recorded in.
pub trait Allowance: Sync {
    /// The endpoint `name` of `connector` as `tool` uses it, and where its Grant stands; `None`
    /// when the tool does not use it.
    fn called(
        &self,
        work: &mut Work,
        tool: &ToolName,
        named: (&str, &str),
    ) -> impl Future<Output = Result<Option<(Endpoint, Standing)>, StoreError>> + Send;

    /// Every endpoint a Grant of `tool` approved as a write, revoked ones included.
    fn writes(
        &self,
        work: &mut Work,
        tool: &ToolName,
    ) -> impl Future<Output = Result<Vec<Endpoint>, StoreError>> + Send;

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

/// Where a model call's usage is metered, in the work of its outcome.
pub trait Meter: Sync {
    fn model_tokens(
        &self,
        work: &mut Work,
        project: &ProjectId,
        entry: (i64, &Usage),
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

    /// Queues `session`'s turn again, as part of `work`, once a model call of it has its outcome.
    fn requeue<'a>(
        &'a self,
        work: &'a mut Work,
        project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> Pending<'a, ()>;
}
