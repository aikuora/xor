//! The platform API's sessions: opening one with an agent, reading it, sending it a message, and
//! reading its durable events after a sequence. Each is an end user's route: a session belongs to
//! the person whose platform token opened it, and to anyone else there is no such session. Each
//! work a route opens first checks that the token still counts, and every refusal of the token's
//! person is recorded with them, within the record's cap.

use axum::Json;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use protocol::one_of;
use serde::{Deserialize, Serialize};
use utoipa::openapi::schema::Object;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{PlatformError, Sent, internal, json_body, platform_error};
use crate::identity::{Bearer, Caller};
use crate::ids::{AgentSessionId, MessageId};
use crate::platform::Platform;
use crate::trees::example_tree;

use super::super::application::{
    MessageError, open_session, own_session, read_events, refuse, send_message,
};
use super::super::domain::{Event, Kept, MESSAGE_MAX_BYTES, SessionState};
use super::super::ports::{Posted, SessionView};

/// Why a request to a session's route was refused, as the record keeps it.
const NO_AGENT: &str = "no_agent";
const NOT_FOUND: &str = "not_found";
pub(super) const INVALID: &str = "invalid";
const BUSY: &str = "busy";

/// The longest agent name the manifest allows.
const AGENT_MAX_CHARS: usize = 64;
/// The events one page holds by default, and at most.
const EVENTS_DEFAULT: u32 = 100;
const EVENTS_MAX: u32 = 500;

pub(super) fn session_states() -> Object {
    one_of(&SessionState::ALL.map(SessionState::as_str))
}

/// A session to open, with an agent of the project's newest version.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = SessionRequest, examples(json!({"agent": "assistant"})))]
pub struct SessionRequestBody {
    #[schema(min_length = 1, max_length = 64)]
    pub agent: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = SessionCreated, examples(json!({"id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f"})))]
pub struct SessionCreatedBody {
    #[schema(format = "uuid")]
    pub id: String,
}

/// A session: its agent, where it stands, and the sequence of its latest event.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Session, examples(json!({
    "id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
    "agent": "assistant",
    "state": "idle",
    "last_seq": 4
})))]
pub struct SessionBody {
    #[schema(format = "uuid")]
    pub id: String,
    pub agent: String,
    #[schema(schema_with = session_states)]
    pub state: String,
    #[schema(minimum = 0)]
    pub last_seq: i64,
}

/// A message to the session's agent, by an id the app makes, so sending it again keeps it once.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = MessageRequest, examples(json!({
    "id": "7b1e3c5a-2d4f-4e6a-9b8c-0d1e2f3a4b5c",
    "text": "Add a note that says hello."
})))]
pub struct MessageRequestBody {
    #[schema(format = "uuid")]
    pub id: String,
    /// At most 32 KiB in UTF-8.
    #[schema(max_length = 32768)]
    pub text: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = MessageAccepted, examples(json!({"seq": 5})))]
pub struct MessageAcceptedBody {
    /// The sequence of the event the message was kept as.
    #[schema(minimum = 1)]
    pub seq: i64,
}

/// A tool call's wait for its approval, kept fourth, with the tree the approval is shown in.
fn session_event_example() -> serde_json::Value {
    serde_json::json!({
        "seq": 4, "turn": 1, "at": "2026-12-21T10:00:02Z",
        "event": {"type": "tool_waiting", "tool_call_id": "t1/a1/c1",
                  "approval_id": "9d8e1b52-3f0a-4c6b-a1e7-7f2d5c3b9e10", "tree": example_tree()}
    })
}

/// One durable event: its sequence in the session, its turn, when it was kept, and what it says.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = SessionEvent, examples(session_event_example))]
pub struct SessionEventBody {
    #[schema(minimum = 1)]
    pub seq: i64,
    #[schema(minimum = 1)]
    pub turn: u32,
    pub at: String,
    pub event: Event,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = SessionEvents, examples(json!({"events": [
    {"seq": 1, "turn": 1, "at": "2026-12-21T10:00:00Z",
     "event": {"type": "message", "id": "7b1e3c5a-2d4f-4e6a-9b8c-0d1e2f3a4b5c", "text": "Hi."}},
    {"seq": 2, "turn": 1, "at": "2026-12-21T10:00:02Z",
     "event": {"type": "answer", "text": "Hello.", "finish": "stop"}},
    {"seq": 3, "turn": 1, "at": "2026-12-21T10:00:02Z",
     "event": {"type": "turn_ended", "reason": "answered"}}
]})))]
pub struct SessionEventsBody {
    pub events: Vec<SessionEventBody>,
}

/// Which events to read: those after `after`, at most `limit`.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct EventsQuery {
    /// The sequence of the last event read; 0, the default, reads from the first.
    #[param(minimum = 0)]
    pub after: Option<i64>,
    /// From 1 to 500; 100 by default.
    #[param(minimum = 1, maximum = 500)]
    pub limit: Option<u32>,
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(open_handler))
        .routes(routes!(read_handler))
        .routes(routes!(message_handler))
        .routes(routes!(events_handler))
}

fn no_session() -> Response {
    platform_error(StatusCode::NOT_FOUND, "no such session")
}

/// Records `acting`'s refusal for `reason`, then gives `refused`; a token that no longer counts
/// gets its 401 instead, and a refusal the record cannot keep is an internal error.
pub(super) async fn refused(
    platform: &Platform,
    acting: &impl Caller,
    (reason, refused): (&str, Response),
) -> Response {
    match refuse(platform, acting, reason).await {
        Ok(()) => refused,
        Err(error) => error.into_response(),
    }
}

/// The refusal of a session `acting`'s person did not start, or that does not exist, recorded.
pub(super) async fn not_theirs(platform: &Platform, acting: &impl Caller) -> Response {
    refused(platform, acting, (NOT_FOUND, no_session())).await
}

pub(super) fn session_body(view: SessionView) -> SessionBody {
    SessionBody {
        id: view.id.to_string(),
        agent: view.agent,
        state: view.state.as_str().to_owned(),
        last_seq: view.last_seq,
    }
}

/// Opens a session of the token's person with an agent the project's newest version declares.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/sessions",
    operation_id = "openSession",
    params(("project_id" = String, Path, format = "uuid")),
    request_body = SessionRequestBody,
    security(("bearer" = [])),
    responses(
        (status = 201, description = "Opened, idle.", body = SessionCreatedBody),
        (status = 400, description = "The body is not one such request.", body = PlatformError),
        (status = 401, description = "No platform token of the project that counts, or console's cookie in its place.", body = PlatformError),
        (status = 404, description = "The project's newest version declares no such agent.", body = PlatformError),
    ),
)]
async fn open_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    sent: Sent,
) -> Response {
    let body = match json_body::<SessionRequestBody>(sent) {
        Ok(body) => body,
        Err(invalid) => return refused(&platform, &acting, (INVALID, invalid)).await,
    };
    let no_agent = || {
        (
            NO_AGENT,
            platform_error(StatusCode::NOT_FOUND, "no such agent"),
        )
    };
    if body.agent.is_empty() || body.agent.chars().count() > AGENT_MAX_CHARS {
        return refused(&platform, &acting, no_agent()).await;
    }
    match open_session((&platform.agents, &platform), &acting, &body.agent).await {
        Ok(Some(id)) => {
            let body = SessionCreatedBody { id: id.to_string() };
            (StatusCode::CREATED, Json(body)).into_response()
        }
        Ok(None) => refused(&platform, &acting, no_agent()).await,
        Err(error) => error.into_response(),
    }
}

/// Reads a session of the token's person: where it stands and the sequence of its latest event.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/sessions/{session_id}",
    operation_id = "readAgentSession",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("session_id" = String, Path, format = "uuid"),
    ),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The session.", body = SessionBody),
        (status = 401, description = "No platform token of the project that counts, or console's cookie in its place.", body = PlatformError),
        (status = 404, description = "No such session of the token's person.", body = PlatformError),
    ),
)]
async fn read_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    Path((_, session)): Path<(String, String)>,
) -> Response {
    // A malformed id names no session, as one of another person's does not.
    let theirs = match AgentSessionId::parse(&session) {
        Ok(session) => own_session(&platform.agents, &acting, &session).await,
        Err(_) => Ok(None),
    };
    match theirs {
        Ok(Some(view)) => Json(session_body(view)).into_response(),
        Ok(None) => not_theirs(&platform, &acting).await,
        Err(error) => error.into_response(),
    }
}

/// Sends a message to a session of the token's person, which starts the session's next turn. Its
/// id is looked up first: a message sent again gets the sequence it was first kept as, even while
/// its turn is under way.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/sessions/{session_id}/messages",
    operation_id = "sendMessage",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("session_id" = String, Path, format = "uuid"),
    ),
    request_body = MessageRequestBody,
    security(("bearer" = [])),
    responses(
        (status = 202, description = "Kept, now or when its id was first sent; its turn is under way or done.", body = MessageAcceptedBody),
        (status = 400, description = "The body is not one such request, its id is not a UUID, or its text is over 32 KiB or holds a NUL character.", body = PlatformError),
        (status = 401, description = "No platform token of the project that counts, or console's cookie in its place.", body = PlatformError),
        (status = 404, description = "No such session of the token's person.", body = PlatformError),
        (status = 409, description = "A turn is under way, and the message's id is new.", body = PlatformError),
    ),
)]
async fn message_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    Path((_, session)): Path<(String, String)>,
    sent: Sent,
) -> Response {
    let Ok(session) = AgentSessionId::parse(&session) else {
        return not_theirs(&platform, &acting).await;
    };
    let body = match json_body::<MessageRequestBody>(sent) {
        Ok(body) => body,
        Err(invalid) => return refused(&platform, &acting, (INVALID, invalid)).await,
    };
    let (Ok(id), true) = (
        MessageId::parse(&body.id),
        body.text.len() <= MESSAGE_MAX_BYTES,
    ) else {
        return refused(&platform, &acting, (INVALID, invalid_message())).await;
    };
    match send_message(&platform.agents, &acting, &session, (&id, &body.text)).await {
        Ok(Posted::Kept(seq)) => {
            (StatusCode::ACCEPTED, Json(MessageAcceptedBody { seq })).into_response()
        }
        Ok(Posted::Busy) => {
            let busy = platform_error(StatusCode::CONFLICT, "a turn is under way");
            refused(&platform, &acting, (BUSY, busy)).await
        }
        Ok(Posted::NoSession) => not_theirs(&platform, &acting).await,
        Err(MessageError::Invalid) => {
            refused(&platform, &acting, (INVALID, invalid_message())).await
        }
        Err(MessageError::Acting(error)) => error.into_response(),
        Err(MessageError::Store(_)) => internal(),
    }
}

fn invalid_message() -> Response {
    platform_error(
        StatusCode::BAD_REQUEST,
        "the id must be a UUID and the text at most 32 KiB without NUL characters",
    )
}

/// Whether `session` is one `acting`'s person started, as the answer to send, its refusal
/// recorded, when it is not.
pub(super) async fn found(
    platform: &Platform,
    acting: &impl Caller,
    session: &AgentSessionId,
) -> Result<(), Response> {
    match own_session(&platform.agents, acting, session).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(not_theirs(platform, acting).await),
        Err(error) => Err(error.into_response()),
    }
}

pub(super) fn event_body(kept: Kept) -> SessionEventBody {
    SessionEventBody {
        seq: kept.seq,
        turn: kept.turn,
        at: kept.at,
        event: kept.event,
    }
}

/// Reads the durable events of a session of the token's person after a sequence, in order.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/sessions/{session_id}/events",
    operation_id = "readSessionEvents",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("session_id" = String, Path, format = "uuid"),
        EventsQuery,
    ),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The events after `after`, oldest first, at most `limit`.", body = SessionEventsBody),
        (status = 400, description = "`after` is negative, or `limit` is outside 1 to 500.", body = PlatformError),
        (status = 401, description = "No platform token of the project that counts, or console's cookie in its place.", body = PlatformError),
        (status = 404, description = "No such session of the token's person.", body = PlatformError),
    ),
)]
async fn events_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    Path((_, session)): Path<(String, String)>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Response {
    let Ok(session) = AgentSessionId::parse(&session) else {
        return not_theirs(&platform, &acting).await;
    };
    let page = query.ok().and_then(|Query(query)| {
        let after = query.after.unwrap_or_default();
        let limit = query.limit.unwrap_or(EVENTS_DEFAULT);
        (after >= 0 && (1..=EVENTS_MAX).contains(&limit)).then_some((after, limit))
    });
    let Some(page) = page else {
        let invalid = platform_error(
            StatusCode::BAD_REQUEST,
            "`after` must be at least 0 and `limit` from 1 to 500",
        );
        return refused(&platform, &acting, (INVALID, invalid)).await;
    };
    match read_events(&platform.agents, &acting, &session, page).await {
        Ok(Some(events)) => Json(SessionEventsBody {
            events: events.into_iter().map(event_body).collect(),
        })
        .into_response(),
        Ok(None) => not_theirs(&platform, &acting).await,
        Err(error) => error.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::{
        MessageAcceptedBody, MessageRequestBody, SessionBody, SessionCreatedBody,
        SessionEventsBody, SessionRequestBody,
    };

    const PLATFORM: &str = "external/platform.openapi.json";

    #[test]
    fn its_bodies_match_the_platform_contract() {
        round_trips::<SessionRequestBody>(PLATFORM, "SessionRequest");
        round_trips::<SessionCreatedBody>(PLATFORM, "SessionCreated");
        round_trips::<SessionBody>(PLATFORM, "Session");
        round_trips::<MessageRequestBody>(PLATFORM, "MessageRequest");
        round_trips::<MessageAcceptedBody>(PLATFORM, "MessageAccepted");
        round_trips::<SessionEventsBody>(PLATFORM, "SessionEvents");
    }
}
