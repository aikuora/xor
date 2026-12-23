//! The use cases of runs: asking for a tool call under the project's newest version, queued at
//! once, handing it out with its version's component, reading it, and failing the runs a
//! revocation leaves without what they need; in `calls`, deciding each call it asks for as a step,
//! and in `attempts`, how each attempt ends and the approval that lets a waiting step leave.

mod attempts;
mod calls;

pub use attempts::{FinishError, allow_step, end_step, finish_run, hold_person};
pub use calls::{AskError, Asked, Decided, ask_call, mark_step, refuse_over_limits, step_of};

use serde_json::Value;

use crate::database::{StoreError, Work};
use crate::governance::{self, DecideError, ToolName};
use crate::identity::{ActingError, Caller};
use crate::ids::{AgentSessionId, PersonId, ProjectId, RunId};

use super::domain::{Ended, HandedOut, RunCall, RunState, SessionRun, ToolCallView};
use super::ports::{Components, Governor, NewRun, RunRecorder, RunStore, Sessions};

/// A tool call accepted: its run, and where it stands.
#[derive(Debug)]
pub struct Accepted {
    pub run: RunId,
    pub state: RunState,
}

/// Why a tool call of a known person was refused, as the record keeps it: no Grant lets its tool
/// run, or the tool call read is no tool call of theirs.
pub const NO_GRANT: &str = "no_grant";
pub const NOT_FOUND: &str = "not_found";
/// Why a tool call was refused whose body is not one tool call, or whose input is not a JSON object
/// without NUL characters.
pub const INVALID: &str = "invalid";

/// Records that the tool call `caller` asked for or read was refused for `reason`, within the
/// record's cap, once their platform token still counts.
pub async fn refuse_tool_call(
    recorder: &impl RunRecorder,
    caller: &impl Caller,
    reason: &str,
) -> Result<(), ActingError> {
    recorder.record_caller_refused(caller, reason).await
}

/// Why a tool call an end user asked for was not accepted.
#[derive(Debug, thiserror::Error)]
pub enum RequestError {
    #[error("the project has no Grant for this tool")]
    NoGrant,
    #[error(transparent)]
    Acting(#[from] ActingError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Stores a run for `tool` with `input`, acting for `caller`'s person, only while every endpoint
/// the tool uses has a Grant that applies, and queues it at once, in a work that first checks their
/// platform token still counts: each call it makes is decided on its own, and a write waits there
/// for its approval. A tool call refused for having no Grant is recorded with its person, within
/// the record's cap.
pub async fn request_tool_call(
    (store, governor, recorder): (&impl RunStore, &impl Governor, &impl RunRecorder),
    caller: &impl Caller,
    (tool, input): (&ToolName, &Value),
) -> Result<Accepted, RequestError> {
    let project = caller.project();
    let decided = match governor.decide(project, tool).await {
        Ok(decided) => decided,
        Err(DecideError::NoGrant) => {
            refuse_tool_call(recorder, caller, NO_GRANT).await?;
            return Err(RequestError::NoGrant);
        }
        Err(DecideError::Store(error)) => return Err(error.into()),
    };
    let mut work = store.begin(project).await?;
    caller.check(&mut work).await?;
    let asked = (project, caller.person());
    let accepted = start(store, &mut work, asked, (tool, input, &decided), None).await?;
    work.commit().await?;
    Ok(accepted)
}

/// Asks for the tool call the session step `step` makes for the session's person, as
/// `request_tool_call` does, once: a session step asking again gets the run it started.
pub async fn request_session_tool_call(
    (store, governor, recorder): (&impl RunStore, &impl Governor, &impl RunRecorder),
    (project, person): (&ProjectId, &PersonId),
    (tool, input): (&ToolName, &Value),
    step: (&AgentSessionId, &str),
) -> Result<Accepted, DecideError> {
    if let Some(started) = store.of_session_step(project, step).await? {
        return Ok(Accepted {
            run: started.run,
            state: started.state,
        });
    }
    let decided = match governor.decide(project, tool).await {
        Err(DecideError::NoGrant) => {
            recorder.record_refused(project, person, NO_GRANT).await?;
            return Err(DecideError::NoGrant);
        }
        decided => decided?,
    };
    let mut work = store.begin(project).await?;
    let asked = (project, person);
    let accepted = start(store, &mut work, asked, (tool, input, &decided), Some(step)).await?;
    work.commit().await?;
    Ok(accepted)
}

/// Stores, as part of `work`, a queued run for `tool` with `input` under what `decided` decided,
/// acting for `person`.
async fn start(
    store: &impl RunStore,
    work: &mut Work,
    (project, person): (&ProjectId, &PersonId),
    (tool, input, decided): (&ToolName, &Value, &governance::Decided),
    session: Option<(&AgentSessionId, &str)>,
) -> Result<Accepted, StoreError> {
    let new = NewRun {
        person,
        tool,
        input,
        version: decided.version.as_ref(),
        session,
    };
    let run = store.create(work, project, new).await?;
    Ok(Accepted {
        run,
        state: RunState::Queued,
    })
}

/// The run the session step `step` started, if one did.
pub async fn session_run(
    store: &impl RunStore,
    project: &ProjectId,
    step: (&AgentSessionId, &str),
) -> Result<Option<SessionRun>, StoreError> {
    store.of_session_step(project, step).await
}

/// Every run a step of `session` started, oldest first.
pub async fn session_runs(
    store: &impl RunStore,
    project: &ProjectId,
    session: &AgentSessionId,
) -> Result<Vec<SessionRun>, StoreError> {
    store.of_session(project, session).await
}

/// Hands out one queued run, once, with the SHA-256 of the component its version's build kept. Its
/// first start is recorded, with its tool call counted, in the transaction that marks it running,
/// so a run handed out again after it waited counts nothing more; the SHA-256 is read in that
/// transaction too, so a run whose component cannot be read stays queued and counts nothing.
pub async fn hand_out_work(
    (store, components, recorder): (&impl RunStore, &impl Components, &impl RunRecorder),
    project: &ProjectId,
) -> Result<Option<HandedOut>, StoreError> {
    let mut claim = store.begin(project).await?;
    let Some((work, person)) = store.claim(&mut claim, project).await? else {
        return Ok(None);
    };
    recorder
        .record_started(&mut claim, project, (&work.run, person.as_ref()))
        .await?;
    let component_sha256 = match &work.version {
        Some(version) => components.component_sha256(&mut claim, version).await?,
        None => None,
    };
    claim.commit().await?;
    Ok(Some(HandedOut {
        work,
        component_sha256,
    }))
}

/// Tells the session that started `ended`, if one did, as part of `work`.
pub(super) async fn tell(
    sessions: &dyn Sessions,
    work: &mut Work,
    project: &ProjectId,
    ended: &Ended,
) -> Result<(), StoreError> {
    match &ended.session {
        Some((session, step)) => sessions.run_ended(work, project, (session, step)).await,
        None => Ok(()),
    }
}

/// The tool call `run`, only to the person it acts for, read in a work that first checks
/// `caller`'s platform token still counts: to anyone else there is no such call, and the refusal
/// is recorded with them, within the record's cap.
pub async fn read_tool_call(
    (store, recorder): (&impl RunStore, &impl RunRecorder),
    caller: &impl Caller,
    run: &RunId,
) -> Result<Option<ToolCallView>, ActingError> {
    let mut work = store.begin(caller.project()).await?;
    caller.check(&mut work).await?;
    let view = store.read(&mut work, caller.project(), run).await?;
    work.commit().await?;
    let view = view.filter(|view| view.person.as_ref() == Some(caller.person()));
    if view.is_none() {
        refuse_tool_call(recorder, caller, NOT_FOUND).await?;
    }
    Ok(view)
}

/// The person `run` acts for, if it names one; whoever reads it, unlike `read_tool_call`.
pub async fn person_of(
    store: &impl RunStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<PersonId>, StoreError> {
    let mut work = store.begin(project).await?;
    let view = store.read(&mut work, project, run).await?;
    work.commit().await?;
    Ok(view.and_then(|view| view.person))
}

/// The person `run` acts for, if it names one, read as part of `work`, so with what else `work`
/// reads and writes.
pub async fn person_in(
    store: &impl RunStore,
    work: &mut Work,
    run: &RunId,
) -> Result<Option<PersonId>, StoreError> {
    store.person_in(work, run).await
}

/// The tool of `run`, only while it is running.
pub async fn running_tool(
    store: &impl RunStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<ToolName>, StoreError> {
    store.running_tool(project, run).await
}

/// The tool of `run` and whether it ended, if it exists.
pub async fn call_of(
    store: &impl RunStore,
    project: &ProjectId,
    run: &RunId,
) -> Result<Option<RunCall>, StoreError> {
    store.call_of(project, run).await
}

/// Fails every run of one of `tools` that waits or is queued, because what it depended on was
/// revoked; `reason` is its output. Each session that started one is told, and each pending
/// approval of one is cancelled, in the same transaction. Running runs are left to end, their
/// calls refused.
pub async fn fail(
    (store, sessions, governor): (&impl RunStore, &dyn Sessions, &impl Governor),
    project: &ProjectId,
    tools: &[ToolName],
    reason: &str,
) -> Result<Vec<RunId>, StoreError> {
    let mut work = store.begin(project).await?;
    let failed = store
        .fail_unstarted(&mut work, (project, tools), reason)
        .await?;
    for ended in &failed {
        tell(sessions, &mut work, project, ended).await?;
    }
    let failed: Vec<RunId> = failed.into_iter().map(|ended| ended.run).collect();
    governor.cancel_approvals(&mut work, &failed).await?;
    work.commit().await?;
    Ok(failed)
}
