//! The platform API's tool calls, and the work API `sandbox` uses: a run handed out, each call it
//! asks for, and how it ended.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use garde::Validate;
use protocol::one_of;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use utoipa::openapi::schema::Object;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::governance::{DecideError, TOOL_NAME_MAX, ToolName};
use crate::http::{PlatformError, error, internal, platform_error, request};
use crate::ids::{ProjectId, RunId};
use crate::platform::Platform;

use super::super::application::{
    FinishError, ask_call, finish_run, hand_out_work, read_tool_call, request_tool_call,
};
use super::super::domain::{Outcome, Refusal, RunState, ToolCallView, Work, holds_nul, storable};
use super::super::ports::Finish;

/// The longest output a run may report; `protocol::RunResult` declares the same limit, which a test
/// below checks.
const OUTPUT_MAX_CHARS: usize = 65_536;

/// A tool call starts waiting for approval, or queued.
fn accepted_states() -> Object {
    one_of(&[RunState::first(true), RunState::first(false)].map(RunState::as_str))
}

fn tool_call_states() -> Object {
    one_of(&RunState::ALL.map(RunState::as_str))
}

/// A call of one of the project's tools, with its input.
#[derive(Debug, Serialize, Deserialize, Validate, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ToolCallRequest, examples(json!({"tool": "add_note", "input": {"text": "hello"}})))]
pub struct ToolCallRequestBody {
    #[garde(length(min = 1, max = TOOL_NAME_MAX))]
    #[schema(min_length = 1, max_length = 64)]
    pub tool: String,
    #[garde(skip)]
    #[schema(value_type = Object)]
    pub input: Value,
}

/// A tool call just accepted: waiting for approval, with the approval that answers it, or queued.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolCallAccepted, examples(
    json!({
        "id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "state": "waiting",
        "approval_id": "9d8e1b52-3f0a-4c6b-a1e7-7f2d5c3b9e10"
    }),
    json!({"id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22", "state": "queued", "approval_id": null})
))]
pub struct ToolCallAcceptedBody {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(schema_with = accepted_states)]
    pub state: String,
    #[schema(required = true, format = "uuid")]
    pub approval_id: Option<String>,
}

/// A tool call's state, and its output once it ran.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolCall, examples(
    json!({
        "id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "tool": "add_note",
        "state": "succeeded",
        "output": "{\"id\":1,\"text\":\"hello\"}"
    }),
    json!({
        "id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "tool": "add_note",
        "state": "waiting",
        "output": null
    })
))]
pub struct ToolCallBody {
    #[schema(format = "uuid")]
    pub id: String,
    pub tool: String,
    #[schema(schema_with = tool_call_states)]
    pub state: String,
    #[schema(required = true)]
    pub output: Option<String>,
}

pub fn platform_router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(request_handler))
        .routes(routes!(read_handler))
}

pub fn internal_router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(work_handler))
        .routes(routes!(call_handler))
        .routes(routes!(result_handler))
}

/// Asks for a tool call; a call whose Grant classifies it as a write waits for approval.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/tool-calls",
    operation_id = "requestToolCall",
    params(("project_id" = String, Path, format = "uuid")),
    request_body = ToolCallRequestBody,
    responses(
        (status = 202, description = "Accepted: waiting for approval, or queued to run.", body = ToolCallAcceptedBody),
        (status = 400, description = "The input is not a JSON object, or holds a NUL character.", body = PlatformError),
        (status = 404, description = "The project has no Grant for the tool.", body = PlatformError),
    ),
)]
async fn request_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    Json(body): Json<ToolCallRequestBody>,
) -> Response {
    let no_grant = || {
        platform_error(
            StatusCode::NOT_FOUND,
            "the project has no Grant for this tool",
        )
    };
    let (Ok(project), true) = (ProjectId::parse(&project), body.validate().is_ok()) else {
        return no_grant();
    };
    let Some(tool) = ToolName::parse(&body.tool) else {
        return no_grant();
    };
    if !body.input.is_object() || holds_nul(&body.input) {
        return platform_error(
            StatusCode::BAD_REQUEST,
            "the input must be an object without NUL characters",
        );
    }
    let accepted = request_tool_call(&platform.runs, &platform, &project, &tool, &body.input).await;
    match accepted {
        Ok(accepted) => {
            let body = ToolCallAcceptedBody {
                id: accepted.run.to_string(),
                state: accepted.state.as_str().to_owned(),
                approval_id: accepted.approval.map(|approval| approval.to_string()),
            };
            (StatusCode::ACCEPTED, Json(body)).into_response()
        }
        Err(DecideError::NoGrant) => no_grant(),
        Err(DecideError::Store(_)) => internal(),
    }
}

/// Reads a tool call's state and output.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/tool-calls/{tool_call_id}",
    operation_id = "readToolCall",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("tool_call_id" = String, Path, format = "uuid"),
    ),
    responses(
        (status = 200, description = "The tool call.", body = ToolCallBody),
        (status = 404, description = "No such tool call.", body = PlatformError),
    ),
)]
async fn read_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
) -> Response {
    let not_found = || platform_error(StatusCode::NOT_FOUND, "no such tool call");
    let (Ok(project), Ok(run)) = (ProjectId::parse(&project), RunId::parse(&run)) else {
        return not_found();
    };
    match read_tool_call(&platform.runs, &project, &run).await {
        Ok(Some(view)) => Json(tool_call_body(&run, view)).into_response(),
        Ok(None) => not_found(),
        Err(_) => internal(),
    }
}

fn tool_call_body(run: &RunId, view: ToolCallView) -> ToolCallBody {
    ToolCallBody {
        id: run.to_string(),
        tool: view.tool,
        state: view.state.as_str().to_owned(),
        output: view.output,
    }
}

/// Hands out one queued run, once, and marks it running.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/work",
    operation_id = "handOutWork",
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "A run to execute.", body = protocol::Work),
        (status = 204, description = "No run is queued."),
        (status = 404, description = "The project id is not a UUID.", body = protocol::Error),
    ),
)]
async fn work_handler(State(platform): State<Platform>, Path(project): Path<String>) -> Response {
    let Ok(project) = ProjectId::parse(&project) else {
        return error(StatusCode::NOT_FOUND, "no such project");
    };
    match hand_out_work(&platform.runs, &project).await {
        Ok(Some(work)) => Json(work_body(work)).into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => internal(),
    }
}

fn work_body(work: Work) -> protocol::Work {
    protocol::Work {
        run_id: work.run.to_string(),
        tool: work.tool.as_str().to_owned(),
        input: work.input,
    }
}

/// Decides a call a running run asks for: `send` with its request only for the run's next call,
/// up to 16, to an endpoint its tool uses with a Grant that applies and a live credential, and at
/// most one call to an endpoint whose Grant approved it as a write; `refused` with why otherwise.
/// Only a refusal a revocation caused is recorded, naming the run and the revocation, once; the
/// record checks the request again before it leaves.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/runs/{run_id}/calls",
    operation_id = "askCall",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("run_id" = String, Path, format = "uuid"),
    ),
    request_body = protocol::AskedCall,
    responses(
        (status = 200, description = "Decided: the request to carry to egress, or why the call may not leave.", body = protocol::CallDecision),
        (status = 400, description = "The asked call is over its limits.", body = protocol::Error),
        (status = 404, description = "The project id or the run id is not a UUID.", body = protocol::Error),
    ),
)]
async fn call_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
    Json(asked): Json<protocol::AskedCall>,
) -> Response {
    let (Ok(project), Ok(run)) = (ProjectId::parse(&project), RunId::parse(&run)) else {
        return error(StatusCode::NOT_FOUND, "no such run");
    };
    let within = asked.endpoint.chars().count() <= protocol::CALL_ENDPOINT_MAX_CHARS
        && asked.body.chars().count() <= protocol::CALL_BODY_MAX_CHARS;
    if !within {
        return error(StatusCode::BAD_REQUEST, "the call is over its limits");
    }
    let decided = ask_call(
        (&platform.runs, &platform),
        (&project, &run),
        (asked.sequence, &asked.endpoint),
    )
    .await;
    match decided {
        Ok(Ok(endpoint)) => {
            let request = request((&project, &run), &endpoint, asked.sequence);
            Json(protocol::CallDecision::send(request)).into_response()
        }
        Ok(Err(refusal)) => Json(refused(refusal)).into_response(),
        Err(_) => internal(),
    }
}

fn refused(refusal: Refusal) -> protocol::CallDecision {
    protocol::CallDecision::refused(refusal.as_str())
}

/// Stores a running run's result.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/runs/{run_id}/result",
    operation_id = "finishRun",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("run_id" = String, Path, format = "uuid"),
    ),
    request_body = protocol::RunResult,
    responses(
        (status = 204, description = "Stored."),
        (status = 400, description = "The result is not valid: an unknown outcome, or an output over its limit.", body = protocol::Error),
        (status = 409, description = "The run is not running.", body = protocol::Error),
    ),
)]
async fn result_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
    Json(body): Json<protocol::RunResult>,
) -> Response {
    let not_running = || error(StatusCode::CONFLICT, "the run is not running");
    let (Ok(project), Ok(run)) = (ProjectId::parse(&project), RunId::parse(&run)) else {
        return not_running();
    };
    let within = body.output.chars().count() <= OUTPUT_MAX_CHARS;
    let (Some(outcome), true) = (Outcome::parse(&body.outcome), within) else {
        return error(StatusCode::BAD_REQUEST, "invalid result");
    };
    let output = storable(&body.output);
    let finish = Finish {
        outcome,
        output: &output,
        startup_micros: body.startup_micros,
    };
    let stores = (&platform.runs, platform.sessions.as_ref());
    match finish_run(stores, &platform.record, &project, &run, finish).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(FinishError::NotRunning) => not_running(),
        Err(FinishError::Store(_)) => internal(),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::*;

    #[test]
    fn the_tool_calls_match_the_platform_contract() {
        round_trips::<ToolCallRequestBody>("external/platform.openapi.json", "ToolCallRequest");
        round_trips::<ToolCallAcceptedBody>("external/platform.openapi.json", "ToolCallAccepted");
        round_trips::<ToolCallBody>("external/platform.openapi.json", "ToolCall");
    }

    /// The `maxLength` the schema of `T` declares for `field`.
    fn max_length<T: utoipa::PartialSchema>(field: &str) -> Option<u64> {
        let schema = serde_json::to_value(T::schema()).unwrap();
        schema["properties"][field]["maxLength"].as_u64()
    }

    #[test]
    fn the_schemas_declare_the_limits_conductor_enforces() {
        let tool = u64::try_from(TOOL_NAME_MAX).ok();
        assert_eq!(max_length::<ToolCallRequestBody>("tool"), tool);
        assert_eq!(max_length::<protocol::Work>("tool"), tool);
        let output = u64::try_from(OUTPUT_MAX_CHARS).ok();
        assert_eq!(max_length::<protocol::RunResult>("output"), output);
    }
}
