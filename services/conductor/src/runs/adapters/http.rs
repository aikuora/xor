//! The platform API's tool calls, and the work API `sandbox` uses.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use garde::Validate;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::governance::{DecideError, TOOL_NAME_MAX, ToolName};
use crate::http::{RequestBody, error, internal};
use crate::ids::{ProjectId, RunId};
use crate::platform::Platform;

use super::super::application::{
    FinishError, finish_run, hand_out_work, read_tool_call, request_tool_call,
};
use super::super::domain::{Outcome, ToolCallView, Work};
use super::super::ports::Finish;

/// The longest output a run may report, as `contracts/internal/work` limits it.
const OUTPUT_MAX_CHARS: usize = 65_536;

#[derive(Debug, Serialize, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct ToolCallRequestBody {
    #[garde(length(min = 1, max = TOOL_NAME_MAX))]
    pub tool: String,
    #[garde(skip)]
    pub input: Value,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolCallAcceptedBody {
    pub id: String,
    pub state: String,
    pub approval_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolCallBody {
    pub id: String,
    pub tool: String,
    pub state: String,
    pub output: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkBody {
    pub run_id: String,
    pub tool: String,
    pub input: Value,
    pub request: RequestBody,
}

#[derive(Debug, Serialize, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
pub struct RunResultBody {
    #[garde(skip)]
    pub outcome: String,
    #[garde(length(max = OUTPUT_MAX_CHARS))]
    pub output: String,
    #[garde(skip)]
    pub startup_micros: u64,
}

pub fn platform_router() -> Router<Platform> {
    Router::new()
        .route(
            "/v1/projects/{project_id}/tool-calls",
            post(request_handler),
        )
        .route(
            "/v1/projects/{project_id}/tool-calls/{tool_call_id}",
            get(read_handler),
        )
}

pub fn internal_router() -> Router<Platform> {
    Router::new()
        .route(
            "/internal/v1/projects/{project_id}/work",
            post(work_handler),
        )
        .route(
            "/internal/v1/projects/{project_id}/runs/{run_id}/result",
            post(result_handler),
        )
}

async fn request_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    Json(body): Json<ToolCallRequestBody>,
) -> Response {
    let no_grant = || {
        error(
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
    if !body.input.is_object() {
        return error(StatusCode::BAD_REQUEST, "the input must be an object");
    }
    let accepted = request_tool_call(
        &platform.runs,
        &platform.governance,
        &project,
        &tool,
        &body.input,
    )
    .await;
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

async fn read_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
) -> Response {
    let not_found = || error(StatusCode::NOT_FOUND, "no such tool call");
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

async fn work_handler(State(platform): State<Platform>, Path(project): Path<String>) -> Response {
    let Ok(project) = ProjectId::parse(&project) else {
        return StatusCode::NO_CONTENT.into_response();
    };
    match hand_out_work(&platform.runs, &project).await {
        Ok(Some(work)) => Json(work_body(&project, work)).into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => internal(),
    }
}

fn work_body(project: &ProjectId, work: Work) -> WorkBody {
    WorkBody {
        request: RequestBody::new(project, &work.run, &work.endpoint),
        run_id: work.run.to_string(),
        tool: work.tool.as_str().to_owned(),
        input: work.input,
    }
}

async fn result_handler(
    State(platform): State<Platform>,
    Path((project, run)): Path<(String, String)>,
    Json(body): Json<RunResultBody>,
) -> Response {
    let not_running = || error(StatusCode::CONFLICT, "the run is not running");
    let (Ok(project), Ok(run)) = (ProjectId::parse(&project), RunId::parse(&run)) else {
        return not_running();
    };
    let (Some(outcome), true) = (Outcome::parse(&body.outcome), body.validate().is_ok()) else {
        return error(StatusCode::BAD_REQUEST, "invalid result");
    };
    let finish = Finish {
        outcome,
        output: &body.output,
        startup_micros: body.startup_micros,
    };
    match finish_run(&platform.runs, &platform.record, &project, &run, finish).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(FinishError::NotRunning) => not_running(),
        Err(FinishError::Store(_)) => internal(),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;
    use crate::http::{ErrorBody, RequestBody};

    use super::*;

    #[test]
    fn the_tool_calls_match_the_platform_contract() {
        round_trips::<ToolCallRequestBody>("platform/openapi.json", "ToolCallRequest");
        round_trips::<ToolCallAcceptedBody>("platform/openapi.json", "ToolCallAccepted");
        round_trips::<ToolCallBody>("platform/openapi.json", "ToolCall");
    }

    #[test]
    fn the_work_matches_its_contract() {
        round_trips::<WorkBody>("internal/work/openapi.json", "Work");
        round_trips::<RunResultBody>("internal/work/openapi.json", "RunResult");
        round_trips::<RequestBody>("internal/signed-request/openapi.json", "Request");
        round_trips::<ErrorBody>("internal/signed-request/openapi.json", "Error");
    }
}
