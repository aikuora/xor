//! Egress's endpoint, where `sandbox` sends a run's call.

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};

use super::super::application::{Ports, send_call};
use super::conductor::ConductorRecorder;
use super::convert::{answer_to_wire, call_from_wire};
use super::external::Connectors;
use super::vault::VaultCredentials;

/// The largest call egress reads: a body of 64 KiB and its request.
const BODY_LIMIT_BYTES: usize = 80 * 1024;

type EgressPorts = Ports<ConductorRecorder, VaultCredentials, Connectors>;

pub fn router(ports: EgressPorts) -> Router {
    Router::new()
        .route("/v1/calls", post(send_handler))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
        .with_state(Arc::new(ports))
}

async fn send_handler(
    State(ports): State<Arc<EgressPorts>>,
    Json(call): Json<protocol::Call>,
) -> Response {
    match send_call(&ports, &call_from_wire(call)).await {
        Ok(answer) => Json(answer_to_wire(answer)).into_response(),
        Err(error) => (
            StatusCode::BAD_GATEWAY,
            Json(protocol::Error {
                error: error.to_string(),
            }),
        )
            .into_response(),
    }
}
