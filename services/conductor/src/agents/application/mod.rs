//! The agent loop's use cases: opening a session of a person with an agent, sending it a message
//! and reading it and its events, only for that person and each in a work that first checks their
//! platform token still counts; taking up turns under a lease, in `runner`; and each turn, in
//! `turn`, with its answers in `answer` and its tool calls in `choice`.

mod answer;
mod choice;
mod runner;
mod trace;
mod turn;

pub use runner::{claim_turn, take_up};
pub use trace::{TraceStep, TurnTrace, trace};
#[cfg(test)]
pub use turn::Taken;

use crate::database::{StoreError, Work};
use crate::identity::{ActingError, Caller};
use crate::ids::{AgentSessionId, MessageId, ProjectId};

use super::domain::{Kept, is_message};
use super::ports::{
    Deployed, Keys, Live, Posted, Refusals, SessionStore, SessionView, Steps, Tools, TurnStore,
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

/// Opens a session of `caller`'s person with the agent `agent`, only while the project's newest
/// version declares it, in a work that first checks their platform token still counts.
pub async fn open_session(
    (store, deployed): (&impl SessionStore, &impl Deployed),
    caller: &impl Caller,
    agent: &str,
) -> Result<Option<AgentSessionId>, ActingError> {
    let project = caller.project();
    if deployed.agent(project, agent).await?.is_none() {
        return Ok(None);
    }
    let mut work = store.begin(project).await?;
    caller.check(&mut work).await?;
    let id = store
        .open(&mut work, project, agent, caller.person())
        .await?;
    work.commit().await?;
    Ok(Some(id))
}

/// Records that `caller`'s request to a session's route was refused for `reason`, within the
/// record's cap of refusals per person, once their platform token still counts.
pub async fn refuse(
    recorder: &impl Refusals,
    caller: &impl Caller,
    reason: &str,
) -> Result<(), ActingError> {
    recorder.record_refused(caller, reason).await
}

/// The session, whoever started it, for the operator's trace.
pub async fn read_session(
    store: &impl SessionStore,
    project: &ProjectId,
    session: &AgentSessionId,
) -> Result<Option<SessionView>, StoreError> {
    store.read(project, session).await
}

/// The session, as part of `work`, only to `caller`'s person, who started it: to anyone else there
/// is no such session.
async fn theirs(
    store: &impl SessionStore,
    work: &mut Work,
    caller: &impl Caller,
    session: &AgentSessionId,
) -> Result<Option<SessionView>, StoreError> {
    let view = store.read_in(work, session).await?;
    Ok(view.filter(|view| view.person.as_ref() == Some(caller.person())))
}

/// The session, only to `caller`'s person, who started it, read in a work that first checks their
/// platform token still counts: to anyone else there is no such session.
pub async fn own_session(
    store: &impl SessionStore,
    caller: &impl Caller,
    session: &AgentSessionId,
) -> Result<Option<SessionView>, ActingError> {
    let mut work = store.begin(caller.project()).await?;
    caller.check(&mut work).await?;
    let view = theirs(store, &mut work, caller, session).await?;
    work.commit().await?;
    Ok(view)
}

/// Why a message was not kept.
#[derive(Debug, thiserror::Error)]
pub enum MessageError {
    #[error("the text is over 32 KiB or holds a NUL character")]
    Invalid,
    #[error(transparent)]
    Acting(#[from] ActingError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Sends the message `id` to `session`, one `caller`'s person started, in a work that first checks
/// their platform token still counts: its id is looked up first, so a message sent again gets the
/// event it was first kept as, even while its turn is under way; a new one is kept and starts a
/// turn only while none is under way.
pub async fn send_message(
    store: &impl SessionStore,
    caller: &impl Caller,
    session: &AgentSessionId,
    (id, text): (&MessageId, &str),
) -> Result<Posted, MessageError> {
    if !is_message(text) {
        return Err(MessageError::Invalid);
    }
    let mut work = store.begin(caller.project()).await?;
    caller.check(&mut work).await?;
    if theirs(store, &mut work, caller, session).await?.is_none() {
        return Ok(Posted::NoSession);
    }
    let message = (id.as_str(), text);
    let posted = store
        .post(&mut work, caller.project(), session, message)
        .await?;
    work.commit().await?;
    Ok(posted)
}

/// The events after `after`, at most `limit`, of `session`, only to `caller`'s person, who started
/// it, read in a work that first checks their platform token still counts.
pub async fn read_events(
    store: &impl SessionStore,
    caller: &impl Caller,
    session: &AgentSessionId,
    page: (i64, u32),
) -> Result<Option<Vec<Kept>>, ActingError> {
    let mut work = store.begin(caller.project()).await?;
    caller.check(&mut work).await?;
    if theirs(store, &mut work, caller, session).await?.is_none() {
        return Ok(None);
    }
    let events = store.events(&mut work, session, page).await?;
    work.commit().await?;
    Ok(Some(events))
}

/// The project's newest sessions, newest first.
pub async fn recent_sessions(
    store: &impl SessionStore,
    project: &ProjectId,
    limit: u32,
) -> Result<Vec<SessionView>, StoreError> {
    store.recent(project, limit).await
}
