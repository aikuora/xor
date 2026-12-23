//! The platform API's tool calls, each asked and read by the end user whose platform token the
//! request carries, and the work API `sandbox` uses: a run handed out, each call it asks for, and
//! how it ended.

use axum::Json;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use garde::Validate;
use protocol::one_of;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;
use utoipa::openapi::schema::Object;
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;

use crate::governance::{TOOL_NAME_MAX, ToolName};
use crate::http::{PlatformError, Sent, call_claims, error, internal, json_body, platform_error};
use crate::identity::{Acting, Bearer};
use crate::ids::{ProjectId, RunId};
use crate::platform::Platform;

use super::super::application::{
    AskError, Asked, Decided, FinishError, INVALID, NO_GRANT, NOT_FOUND, RequestError, ask_call,
    finish_run, hand_out_work, read_tool_call, refuse_over_limits, refuse_tool_call,
    request_tool_call,
};
use super::super::domain::{HandedOut, Outcome, RunState, ToolCallView, holds_nul, storable};
use super::super::ports::Finish;

/// The longest output a run may report; `protocol::RunResult` declares the same limit, which a test
/// below checks.
const OUTPUT_MAX_CHARS: usize = 65_536;

/// A tool call is queued at once; each call its run makes is decided on its own.
fn accepted_states() -> Object {
    one_of(&[RunState::Queued.as_str()])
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

/// A tool call just accepted, queued to run.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolCallAccepted, examples(
    json!({"id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22", "state": "queued"})
))]
pub struct ToolCallAcceptedBody {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(schema_with = accepted_states)]
    pub state: String,
}

/// A tool call's state, its output once it ran, and, while one of its calls waits for its
/// approval, that approval.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ToolCall, examples(
    json!({
        "id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "tool": "add_note",
        "state": "succeeded",
        "output": "{\"id\":1,\"text\":\"hello\"}",
        "approval_id": null
    }),
    json!({
        "id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "tool": "add_note",
        "state": "waiting",
        "output": null,
        "approval_id": "9d8e1b52-3f0a-4c6b-a1e7-7f2d5c3b9e10"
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
    #[schema(required = true, format = "uuid")]
    pub approval_id: Option<String>,
}

pub fn platform_router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(request_handler))
        .routes(routes!(read_handler))
}

pub fn internal_router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(work_handler))
        .routes(routes!(call_handler).layer(DefaultBodyLimit::max(protocol::CALL_MAX_BYTES)))
        .routes(routes!(result_handler))
}

/// Records the refusal of `acting`'s tool call for `reason`, then gives `refused`; a token that no
/// longer counts gets its 401 instead.
async fn refused(
    platform: &Platform,
    acting: &Acting,
    (reason, refused): (&str, Response),
) -> Response {
    match refuse_tool_call(platform, acting, reason).await {
        Ok(()) => refused,
        Err(error) => error.into_response(),
    }
}

/// Asks for a tool call, queued at once; each call its run makes whose Grant classifies it as a
/// write waits there for the approval of the token's person.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/tool-calls",
    operation_id = "requestToolCall",
    params(("project_id" = String, Path, format = "uuid")),
    request_body = ToolCallRequestBody,
    security(("bearer" = [])),
    responses(
        (status = 202, description = "Accepted: queued to run.", body = ToolCallAcceptedBody),
        (status = 400, description = "The body is not one such request, or its input is not a JSON object or holds a NUL character; the refusal is recorded with the token's person.", body = PlatformError),
        (status = 401, description = "No platform token of the project that counts, or console's cookie in its place.", body = PlatformError),
        (status = 404, description = "The project has no Grant for the tool; the refusal is recorded with the token's person.", body = PlatformError),
    ),
)]
async fn request_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    sent: Sent,
) -> Response {
    let body = match json_body::<ToolCallRequestBody>(sent) {
        Ok(body) => body,
        Err(invalid) => return refused(&platform, &acting, (INVALID, invalid)).await,
    };
    let no_grant = || {
        platform_error(
            StatusCode::NOT_FOUND,
            "the project has no Grant for this tool",
        )
    };
    let tool = ToolName::parse(&body.tool).filter(|_| body.validate().is_ok());
    let Some(tool) = tool else {
        return refused(&platform, &acting, (NO_GRANT, no_grant())).await;
    };
    if !body.input.is_object() || holds_nul(&body.input) {
        let invalid = platform_error(
            StatusCode::BAD_REQUEST,
            "the input must be an object without NUL characters",
        );
        return refused(&platform, &acting, (INVALID, invalid)).await;
    }
    let stores = (&platform.runs, &platform, &platform);
    let accepted = request_tool_call(stores, &acting, (&tool, &body.input)).await;
    match accepted {
        Ok(accepted) => {
            let body = ToolCallAcceptedBody {
                id: accepted.run.to_string(),
                state: accepted.state.as_str().to_owned(),
            };
            (StatusCode::ACCEPTED, Json(body)).into_response()
        }
        Err(RequestError::NoGrant) => no_grant(),
        Err(RequestError::Acting(error)) => error.into_response(),
        Err(RequestError::Store(_)) => internal(),
    }
}

/// Reads the state and output of a tool call the token's person asked for: one whose step the
/// person rejected, or whose approval expired, ended so, and nothing was sent.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/tool-calls/{tool_call_id}",
    operation_id = "readToolCall",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("tool_call_id" = String, Path, format = "uuid"),
    ),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The tool call.", body = ToolCallBody),
        (status = 401, description = "No platform token of the project that counts, or console's cookie in its place.", body = PlatformError),
        (status = 404, description = "No such tool call of the token's person.", body = PlatformError),
    ),
)]
async fn read_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    Path((_, run)): Path<(String, String)>,
) -> Response {
    let not_found = || platform_error(StatusCode::NOT_FOUND, "no such tool call");
    let Ok(run) = RunId::parse(&run) else {
        return refused(&platform, &acting, (NOT_FOUND, not_found())).await;
    };
    match read_tool_call((&platform.runs, &platform), &acting, &run).await {
        Ok(Some(view)) => Json(tool_call_body(&run, view)).into_response(),
        Ok(None) => not_found(),
        Err(error) => error.into_response(),
    }
}

fn tool_call_body(run: &RunId, view: ToolCallView) -> ToolCallBody {
    ToolCallBody {
        id: run.to_string(),
        tool: view.tool,
        state: view.state.as_str().to_owned(),
        output: view.output,
        approval_id: view.approval.map(|approval| approval.to_string()),
    }
}

/// Hands out one queued run, once, and marks it running, with its version and the SHA-256 of the
/// component that version's build kept, which is the only component its tool may run from.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/work",
    operation_id = "handOutWork",
    params(("project_id" = String, Path, format = "uuid")),
    security(("project" = [])),
    responses(
        (status = 200, description = "A run to execute, with its version's component.", body = protocol::Work),
        (status = 204, description = "No run is queued."),
        (status = 404, description = "The project id is not a UUID.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn work_handler(State(platform): State<Platform>, Path(project): Path<String>) -> Response {
    let Ok(project) = ProjectId::parse(&project) else {
        return error(StatusCode::NOT_FOUND, "no such project");
    };
    let stores = (&platform.runs, &platform.deploys, &platform);
    match hand_out_work(stores, &project).await {
        Ok(Some(handed)) => Json(work_body(handed)).into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => internal(),
    }
}

fn work_body(
    HandedOut {
        work,
        component_sha256,
    }: HandedOut,
) -> protocol::Work {
    protocol::Work {
        run_id: work.run.to_string(),
        tool: work.tool.as_str().to_owned(),
        input: work.input,
        version_id: work.version.map(|version| version.to_string()),
        component_sha256,
    }
}

/// Decides a call a running run asks for, as a step of the run: `send` with its request for the
/// run's next call, up to 16, to an endpoint its tool uses with a Grant that applies and a live
/// credential, when it reads or once its write was approved, naming its step and endpoint, and
/// never its facts, which the record answers once it records the call; `wait` for a write, which
/// waits for
/// the approval of the person the run acts for; `replay` with the answer a step got in an earlier
/// attempt, which does not leave again; `refused` with why otherwise, among them a call that
/// differs from its saved step and a step sent with no answer known. A body that is not the call's
/// facts, as its endpoint declares them, is refused before any step is saved. A refusal a revocation
/// caused is recorded naming the run and the revocation, once; any other, a call over its limits
/// or whose body is not its facts among them, with the person the run acts for, within the
/// record's cap, past which it gets the same answer and leaves no entry. The record checks the
/// request again before it leaves.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/runs/{run_id}/calls",
    operation_id = "askCall",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("run_id" = String, Path, format = "uuid"),
    ),
    request_body = protocol::AskedCall,
    security(("project" = [])),
    responses(
        (status = 200, description = "Decided: the request to carry to egress, the answer saved for its step, that it waits for its approval, or why it may not leave.", body = protocol::CallDecision),
        (status = 400, description = "The asked call is over its limits, or its body is not its facts: not a JSON object of the fields its endpoint declares, with a key given twice, a number not in its shortest form or an integer beyond 2^53 - 1 in magnitude.", body = protocol::Error),
        (status = 404, description = "The project id or the run id is not a UUID.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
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
        && asked.body.len() <= protocol::CALL_BODY_MAX_BYTES;
    if !within {
        return over_limits(&platform, (&project, &run)).await;
    }
    let call = Asked {
        sequence: asked.sequence,
        endpoint: &asked.endpoint,
        body: &asked.body,
    };
    let sessions = platform.sessions.as_ref();
    let stores = (&platform.runs, &platform, &platform, sessions);
    let decision = match ask_call(stores, (&project, &run), call).await {
        Ok(Decided::Send(sending)) => {
            let named = ((&run, &sending.step), &sending.endpoint, asked.sequence);
            match platform.requests.sign(&project, call_claims(named)) {
                Ok(request) => protocol::CallDecision::send(request),
                Err(_) => return internal(),
            }
        }
        Ok(Decided::Replay(answer)) => protocol::CallDecision::replay(answer),
        Ok(Decided::Wait) => protocol::CallDecision::wait(),
        Ok(Decided::Refused(refusal)) => protocol::CallDecision::refused(refusal.as_str()),
        Err(AskError::Facts(refusal)) => {
            return error(StatusCode::BAD_REQUEST, refusal.to_string());
        }
        Err(AskError::Store(_)) => return internal(),
    };
    Json(decision).into_response()
}

/// The call route's answer to a call over its limits, once its refusal is recorded with the person
/// its run acts for.
async fn over_limits(platform: &Platform, ids: (&ProjectId, &RunId)) -> Response {
    match refuse_over_limits(platform, ids).await {
        Ok(()) => error(StatusCode::BAD_REQUEST, "the call is over its limits"),
        Err(_) => internal(),
    }
}

/// Stores how a running run's attempt ended, and its time in `sandbox`.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/runs/{run_id}/result",
    operation_id = "finishRun",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("run_id" = String, Path, format = "uuid"),
    ),
    request_body = protocol::RunResult,
    security(("project" = [])),
    responses(
        (status = 204, description = "Stored: the run ended, or, for `waiting`, waits for its call's approval or is queued again once that came."),
        (status = 400, description = "The result is not valid: an unknown outcome, or an output over its limit.", body = protocol::Error),
        (status = 409, description = "The run is not running, or it reports `waiting` with no call that waits for its approval.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn result_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
    Json(body): Json<protocol::RunResult>,
) -> Response {
    let not_running = || error(StatusCode::CONFLICT, FinishError::NotRunning.to_string());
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
        run_micros: body.run_micros,
    };
    let stores = (&platform.runs, platform.sessions.as_ref());
    match finish_run(stores, &platform, &project, &run, finish).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(refusal @ (FinishError::NotRunning | FinishError::NoWait)) => {
            error(StatusCode::CONFLICT, refusal.to_string())
        }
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
