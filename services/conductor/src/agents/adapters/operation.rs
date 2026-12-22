//! The operation API's sessions, for the builder: a project's newest sessions, and a session's
//! trace, each only for the operator who made the project. Never content. Their paths name the
//! project and session as the platform API's session routes do, since both APIs are served on one
//! router.

use std::collections::BTreeMap;

use axum::extract::{Path, Query, State, rejection::QueryRejection};
use axum::{
    Json,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use protocol::{ProviderKind, one_of};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema, openapi::schema::Object};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::http::{PlatformError, bearer, internal, platform_error};
use crate::ids::{AgentSessionId, ProjectId};
use crate::platform::Platform;
use crate::tenancy::{TenancyError, operated};

use super::super::application::{TraceStep, TurnTrace, read_session, recent_sessions, trace};
use super::super::ports::SessionView;
use super::http::session_states;

/// The sessions one page holds by default, and at most.
const SESSIONS_DEFAULT: u32 = 20;
const SESSIONS_MAX: u32 = 100;

fn step_kinds() -> Object {
    one_of(&["model", "tool"])
}

/// A session of the project: its agent, where it stands, and when it was opened.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = SessionSummary, examples(json!({
    "id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
    "agent": "assistant",
    "state": "idle",
    "created_at": "2026-12-21T10:00:00Z"
})))]
pub struct SessionSummaryBody {
    #[schema(format = "uuid")]
    pub id: String,
    pub agent: String,
    #[schema(schema_with = session_states)]
    pub state: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Sessions, examples(json!({"sessions": [{
    "id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
    "agent": "assistant",
    "state": "idle",
    "created_at": "2026-12-21T10:00:00Z"
}]})))]
pub struct SessionsBody {
    pub sessions: Vec<SessionSummaryBody>,
}

/// The provider a model step asked: its declared name and the API it speaks.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = TraceProvider, examples(json!({"name": "anthropic", "kind": "anthropic"})))]
pub struct TraceProviderBody {
    pub name: String,
    pub kind: ProviderKind,
}

/// One step of a turn: a model step or a tool call, without its content.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = TraceStep, examples(json!({
    "session_step": "t1/a1/1",
    "kind": "model",
    "state": "answered",
    "start": "2026-12-21T10:00:01Z",
    "duration_ms": 1830,
    "provider": {"name": "anthropic", "kind": "anthropic"},
    "model": "claude-sonnet-4-5",
    "tokens": {"input": 812, "output": 64},
    "finish": "tool_calls",
    "tool": null,
    "run_state": null,
    "error_code": null
})))]
pub struct TraceStepBody {
    pub session_step: String,
    #[schema(schema_with = step_kinds)]
    pub kind: String,
    /// A model step's `open`, `answered`, `failed`, `uncertain` or `refused`; a tool call's
    /// `called`, `waiting`, `succeeded` or `failed`.
    pub state: String,
    pub start: String,
    #[schema(required = true)]
    pub duration_ms: Option<i64>,
    #[schema(required = true)]
    pub provider: Option<TraceProviderBody>,
    #[schema(required = true)]
    pub model: Option<String>,
    /// The tokens metered for a model step, by kind.
    #[schema(required = true)]
    pub tokens: Option<BTreeMap<String, i64>>,
    #[schema(required = true)]
    pub finish: Option<String>,
    #[schema(required = true)]
    pub tool: Option<String>,
    /// The state of the run a tool call started, once it has one.
    #[schema(required = true)]
    pub run_state: Option<String>,
    /// A failure's code, or why the record refused a model step.
    #[schema(required = true)]
    pub error_code: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = TurnTrace, examples(json!({"turn": 1, "steps": [{
    "session_step": "t1/a1/1",
    "kind": "model",
    "state": "failed",
    "start": "2026-12-21T10:00:01Z",
    "duration_ms": 420,
    "provider": {"name": "anthropic", "kind": "anthropic"},
    "model": "claude-sonnet-4-5",
    "tokens": {},
    "finish": null,
    "tool": null,
    "run_state": null,
    "error_code": "rate_limited"
}]})))]
pub struct TurnTraceBody {
    #[schema(minimum = 1)]
    pub turn: u32,
    pub steps: Vec<TraceStepBody>,
}

/// A session's trace: the session, then each turn's steps in the order the turn took them.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = SessionTrace, examples(json!({
    "session": {
        "id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
        "agent": "assistant",
        "state": "idle",
        "created_at": "2026-12-21T10:00:00Z"
    },
    "turns": [{"turn": 1, "steps": [{
        "session_step": "t1/a1/c1",
        "kind": "tool",
        "state": "succeeded",
        "start": "2026-12-21T10:00:03Z",
        "duration_ms": 2010,
        "provider": null,
        "model": null,
        "tokens": null,
        "finish": null,
        "tool": "add_note",
        "run_state": "succeeded",
        "error_code": null
    }]}]
})))]
pub struct SessionTraceBody {
    pub session: SessionSummaryBody,
    pub turns: Vec<TurnTraceBody>,
}

/// How many sessions to read.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct SessionsQuery {
    /// From 1 to 100; 20 by default.
    #[param(minimum = 1, maximum = 100)]
    pub limit: Option<u32>,
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(sessions_handler))
        .routes(routes!(trace_handler))
}

fn summary(view: SessionView) -> SessionSummaryBody {
    SessionSummaryBody {
        id: view.id.to_string(),
        agent: view.agent,
        state: view.state.as_str().to_owned(),
        created_at: view.created_at,
    }
}

fn step_body(step: TraceStep) -> TraceStepBody {
    match step {
        TraceStep::Model(model) => TraceStepBody {
            session_step: model.step,
            kind: "model".to_owned(),
            state: model.state.to_owned(),
            start: model.start,
            duration_ms: model.duration_ms,
            provider: Some(TraceProviderBody {
                name: model.provider.name,
                kind: model.provider.kind,
            }),
            model: Some(model.model),
            tokens: Some(model.tokens.into_iter().collect()),
            finish: model.finish,
            tool: None,
            run_state: None,
            error_code: model.error_code,
        },
        TraceStep::Tool(tool, run) => TraceStepBody {
            session_step: tool.step,
            kind: "tool".to_owned(),
            state: tool.state,
            start: tool.start,
            duration_ms: tool.duration_ms,
            provider: None,
            model: None,
            tokens: None,
            finish: None,
            tool: Some(tool.tool),
            run_state: run.map(str::to_owned),
            error_code: tool.error_code,
        },
    }
}

fn turn_body(turn: TurnTrace) -> TurnTraceBody {
    TurnTraceBody {
        turn: turn.turn,
        steps: turn.steps.into_iter().map(step_body).collect(),
    }
}

/// The project, when the operator whose credential `headers` carry made it.
async fn project_of(
    platform: &Platform,
    headers: &HeaderMap,
    project: &str,
) -> Result<ProjectId, Response> {
    let refused = |error: TenancyError| match error {
        TenancyError::Unauthorized => {
            platform_error(StatusCode::UNAUTHORIZED, "no valid operator credential")
        }
        TenancyError::Store(_) => internal(),
        _ => platform_error(StatusCode::NOT_FOUND, "no such project of this operator"),
    };
    let secret = bearer(headers).unwrap_or_default();
    let parsed = ProjectId::parse(project).map_err(|_| TenancyError::NotFound);
    let project = match parsed {
        Ok(project) => project,
        Err(error) => return Err(refused(error)),
    };
    operated(&platform.tenancy, secret, &project)
        .await
        .map_err(refused)?;
    Ok(project)
}

/// Reads the project's newest sessions, newest first.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/sessions",
    operation_id = "listSessions",
    security(("operator" = [])),
    params(("project_id" = String, Path, format = "uuid"), SessionsQuery),
    responses(
        (status = 200, description = "The newest sessions, at most `limit`.", body = SessionsBody),
        (status = 400, description = "`limit` is outside 1 to 100.", body = PlatformError),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 404, description = "No such project of this operator.", body = PlatformError),
    ),
)]
async fn sessions_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path(project): Path<String>,
    query: Result<Query<SessionsQuery>, QueryRejection>,
) -> Response {
    let project = match project_of(&platform, &headers, &project).await {
        Ok(project) => project,
        Err(refused) => return refused,
    };
    let limit = query
        .ok()
        .map(|Query(query)| query.limit.unwrap_or(SESSIONS_DEFAULT))
        .filter(|limit| (1..=SESSIONS_MAX).contains(limit));
    let Some(limit) = limit else {
        return platform_error(StatusCode::BAD_REQUEST, "`limit` must be from 1 to 100");
    };
    match recent_sessions(&platform.agents, &project, limit).await {
        Ok(views) => Json(SessionsBody {
            sessions: views.into_iter().map(summary).collect(),
        })
        .into_response(),
        Err(_) => internal(),
    }
}

/// Reads a session's trace: each turn's model steps and tool calls, never their content.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/sessions/{session_id}/trace",
    operation_id = "traceSession",
    security(("operator" = [])),
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("session_id" = String, Path, format = "uuid"),
    ),
    responses(
        (status = 200, description = "The trace.", body = SessionTraceBody),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 404, description = "No such project of this operator, or no such session.", body = PlatformError),
    ),
)]
async fn trace_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path((project, session)): Path<(String, String)>,
) -> Response {
    let project = match project_of(&platform, &headers, &project).await {
        Ok(project) => project,
        Err(refused) => return refused,
    };
    let no_session = || platform_error(StatusCode::NOT_FOUND, "no such session");
    let Ok(session) = AgentSessionId::parse(&session) else {
        return no_session();
    };
    let view = match read_session(&platform.agents, &project, &session).await {
        Ok(Some(view)) => view,
        Ok(None) => return no_session(),
        Err(_) => return internal(),
    };
    match trace((&platform.agents, &platform), &project, &session).await {
        Ok(turns) => Json(SessionTraceBody {
            session: summary(view),
            turns: turns.into_iter().map(turn_body).collect(),
        })
        .into_response(),
        Err(_) => internal(),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::{SessionSummaryBody, SessionTraceBody, SessionsBody, TraceStepBody};

    const OPERATION: &str = "external/operation.openapi.json";

    #[test]
    fn its_bodies_match_the_operation_contract() {
        round_trips::<SessionSummaryBody>(OPERATION, "SessionSummary");
        round_trips::<SessionsBody>(OPERATION, "Sessions");
        round_trips::<TraceStepBody>(OPERATION, "TraceStep");
        round_trips::<SessionTraceBody>(OPERATION, "SessionTrace");
    }
}
