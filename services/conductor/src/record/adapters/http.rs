//! The record-before-sending API `egress` calls before every external call and model call. A call
//! leaves only with its run running, the run's own request, a Grant that applies, a live
//! credential and a sequence its run has not recorded; a model call's routes are in `model_calls`.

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
        (status = 409, description = "Refused: the run is not running, the request is not the run's own, no Grant of its tool applies to it, its connector has no live credential, or the run's call of its sequence, the first until a request names its own, is recorded already; a refusal a revocation caused is recorded with the run and the revocation.", body = protocol::Error),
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
        (&platform.record, &platform.runs, &platform),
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
        Err(refusal @ (RecordError::NotAllowed | RecordError::Revoked | RecordError::Recorded)) => {
            error(StatusCode::CONFLICT, refusal.to_string())
        }
        Err(RecordError::Store(_)) => internal(),
    }
}
