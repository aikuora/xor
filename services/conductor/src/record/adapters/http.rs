//! The record-before-sending API `egress` calls before every external call.

use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{error, internal, parse_request};
use crate::platform::Platform;

use super::super::application::{RecordError, record_call};

pub fn internal_router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new().routes(routes!(record_handler))
}

/// Writes the record entry of a call that is about to leave.
#[utoipa::path(
    post,
    path = "/internal/v1/records",
    operation_id = "recordCall",
    request_body = protocol::Call,
    responses(
        (status = 201, description = "Recorded: the call may leave.", body = protocol::Recorded),
        (status = 409, description = "Refused: the run is not running, or the request is not the run's own.", body = protocol::Error),
    ),
)]
async fn record_handler(
    State(platform): State<Platform>,
    Json(call): Json<protocol::Call>,
) -> Response {
    let refused = || {
        error(
            StatusCode::CONFLICT,
            "the run is not running, or the call is not its own",
        )
    };
    let Some((project, run, endpoint)) = parse_request(&call.request) else {
        return refused();
    };
    let recorded = record_call(
        &platform.record,
        &platform.runs,
        &project,
        &run,
        (&endpoint, &call.body),
    )
    .await;
    match recorded {
        Ok(entry_id) => {
            (StatusCode::CREATED, Json(protocol::Recorded { entry_id })).into_response()
        }
        Err(RecordError::NotItsCall) => refused(),
        Err(RecordError::Store(_)) => internal(),
    }
}
