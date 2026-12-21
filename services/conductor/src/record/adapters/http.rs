//! The record-before-sending API `egress` calls before every external call and model call. A call
//! leaves only as runs' rule on a run's calls allows it, checked again here: its run running, an
//! endpoint its tool uses, a Grant that applies, a live credential, the run's next sequence up to
//! the most calls and at most one write; a model call's routes are in `model_calls`.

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

use super::super::application::{Asked, RecordError, record_call};
use super::model_calls;

pub fn internal_router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(record_handler))
        .merge(model_calls::router())
}

/// Writes the record entry of a call that is about to leave.
#[utoipa::path(
    post,
    path = "/internal/v1/records",
    operation_id = "recordCall",
    request_body = protocol::Call,
    responses(
        (status = 201, description = "Recorded: the call may leave.", body = protocol::Recorded),
        (status = 409, description = "Refused: the run is not running, its tool does not use the request's endpoint exactly as the request names it, no Grant that applies allows it, its connector has no live credential, its sequence is not the run's next or is past the 16 calls a run may make, or it would be the run's second call to an endpoint a Grant approved as a write; a refusal a revocation caused is recorded with the run and the revocation.", body = protocol::Error),
    ),
)]
async fn record_handler(
    State(platform): State<Platform>,
    Json(call): Json<protocol::Call>,
) -> Response {
    let refused = || {
        error(
            StatusCode::CONFLICT,
            "refused: the request names no run's call",
        )
    };
    let Some((project, run, endpoint, sequence)) = parse_request(&call.request) else {
        return refused();
    };
    let asked = Asked {
        endpoint: &endpoint,
        sequence,
        body: &call.body,
    };
    let recorded = record_call(
        (&platform.record, &platform.runs, &platform),
        &project,
        &run,
        asked,
    )
    .await;
    match recorded {
        Ok(entry_id) => {
            (StatusCode::CREATED, Json(protocol::Recorded { entry_id })).into_response()
        }
        Err(RecordError::Store(_)) => internal(),
        Err(refusal) => error(StatusCode::CONFLICT, refusal.to_string()),
    }
}
