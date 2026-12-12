//! The record-before-sending API `egress` calls before every external call.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};

use crate::http::{error, internal, parse_request};
use crate::platform::Platform;

use super::super::application::{RecordError, record_call};

pub fn internal_router() -> Router<Platform> {
    Router::new().route("/internal/v1/records", post(record_handler))
}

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
