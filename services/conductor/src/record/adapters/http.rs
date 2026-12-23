//! The record-before-sending API `egress` calls before every external call and model call. A call
//! leaves only as runs' rule on a run's calls allows it, checked again here: its run running, an
//! endpoint its tool uses, a Grant that applies, a live credential, and the step the call route
//! saved and let out, never sent, with the same facts; a model call's routes, and the outcome route
//! both kinds of call report to, are in `model_calls`.

use axum::{
    Json,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;

use crate::http::{error, internal, parse_request};
use crate::platform::Platform;

use super::super::application::{Asked, RecordError, record_call};
use super::model_calls;

pub fn internal_router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(record_handler).layer(DefaultBodyLimit::max(protocol::CALL_MAX_BYTES)))
        .merge(model_calls::router())
}

/// Writes the record entry of a call that is about to leave, and marks its step sent.
#[utoipa::path(
    post,
    path = "/internal/v1/records",
    operation_id = "recordCall",
    request_body = protocol::Call,
    security(("egress" = [])),
    responses(
        (status = 201, description = "Recorded: the call may leave.", body = protocol::Recorded),
        (status = 409, description = "Refused: the run is not running, its tool does not use the request's endpoint exactly as the request names it, no Grant that applies allows it, its connector has no live credential, or the request is no step the call route let out: none, one that waits for its approval, one rejected or whose approval expired, one already sent, or one whose sequence, endpoint or facts differ from the body's; a refusal a revocation caused is recorded with the run and the revocation, and any other with the person the run acts for, within the record's cap, past which the same answer comes and no entry is kept.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, or a project's own key.", body = protocol::Error),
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
    let Some(named) = parse_request(&call.request) else {
        return refused();
    };
    let asked = Asked {
        step: &named.step,
        endpoint: &named.endpoint,
        sequence: named.sequence,
        body: &call.body,
    };
    let recorded = record_call(
        (
            &platform.record,
            &platform.runs,
            &platform,
            &platform.metering,
        ),
        &named.project,
        &named.run,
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
