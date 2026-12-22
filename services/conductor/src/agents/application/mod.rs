//! The agent loop's use cases: opening a session with an agent, sending it a message and reading
//! it and its events; taking up turns under a lease, in `runner`; and each turn, in `turn`, with
//! its answers in `answer` and its tool calls in `choice`.

mod answer;
mod choice;
mod runner;
mod trace;
mod turn;

pub use runner::{claim_turn, take_up};
pub use trace::{TraceStep, TurnTrace, trace};
#[cfg(test)]
pub use turn::Taken;

use crate::database::StoreError;
use crate::ids::{AgentSessionId, MessageId, ProjectId};

use super::domain::{Kept, is_message};
use super::ports::{
    Deployed, Keys, Live, Posted, SessionStore, SessionView, Steps, Tools, TurnStore,
};

/// Where a session's own rows are kept and its live text goes.
pub trait Stores: SessionStore + TurnStore + Live {}

impl<T: SessionStore + TurnStore + Live> Stores for T {}

/// What a turn asks of the other modules: the newest version's agent, the provider's key, the
/// record's model steps, and tool calls.
pub trait Modules: Deployed + Keys + Steps + Tools {}

impl<T: Deployed + Keys + Steps + Tools> Modules for T {}

/// The ports a turn goes through: its stores, the other modules, `egress`'s model calls, and the
/// clock it waits on before each retry.
pub struct Loop<'a, S, P, M, C> {
    pub store: &'a S,
    pub platform: &'a P,
    pub models: &'a M,
    pub clock: &'a C,
}

/// Opens a session with the agent `agent`, only while the project's newest version declares it.
pub async fn open_session(
    (store, deployed): (&impl SessionStore, &impl Deployed),
    project: &ProjectId,
    agent: &str,
) -> Result<Option<AgentSessionId>, StoreError> {
    if deployed.agent(project, agent).await?.is_none() {
        return Ok(None);
    }
    store.open(project, agent).await.map(Some)
}

pub async fn read_session(
    store: &impl SessionStore,
    project: &ProjectId,
    session: &AgentSessionId,
) -> Result<Option<SessionView>, StoreError> {
    store.read(project, session).await
}

/// Why a message was not kept.
#[derive(Debug, thiserror::Error)]
pub enum MessageError {
    #[error("the text is over 32 KiB or holds a NUL character")]
    Invalid,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Sends the message `id` to `session`: its id is looked up first, so a message sent again gets
/// the event it was first kept as, even while its turn is under way; a new one is kept and starts
/// a turn only while none is under way.
pub async fn send_message(
    store: &impl SessionStore,
    project: &ProjectId,
    session: &AgentSessionId,
    (id, text): (&MessageId, &str),
) -> Result<Posted, MessageError> {
    if !is_message(text) {
        return Err(MessageError::Invalid);
    }
    Ok(store.post(project, session, (id.as_str(), text)).await?)
}

/// The session's events after `after`, at most `limit`.
pub async fn read_events(
    store: &impl SessionStore,
    project: &ProjectId,
    session: &AgentSessionId,
    page: (i64, u32),
) -> Result<Vec<Kept>, StoreError> {
    store.events(project, session, page).await
}

/// The project's newest sessions, newest first.
pub async fn recent_sessions(
    store: &impl SessionStore,
    project: &ProjectId,
    limit: u32,
) -> Result<Vec<SessionView>, StoreError> {
    store.recent(project, limit).await
}
