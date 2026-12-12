//! Egress's endpoint, where `sandbox` sends a run's call.

use std::sync::Arc;

use axum::{
    Json,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::super::application::{Ports, send_call};
use super::conductor::ConductorRecorder;
use super::convert::{answer_to_wire, call_from_wire};
use super::external::Connectors;
use super::vault::VaultCredentials;

/// The largest call egress reads: a body of 64 KiB and its request.
const BODY_LIMIT_BYTES: usize = 80 * 1024;

/// The ports `egress` serves with: `conductor`, `vault` and the connectors' external systems.
pub type EgressPorts = Ports<ConductorRecorder, VaultCredentials, Connectors>;

pub fn router() -> OpenApiRouter<Arc<EgressPorts>> {
    OpenApiRouter::new()
        .routes(routes!(send_handler))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
}

/// Records, sends and answers a run's call; nothing is sent unless conductor recorded it.
#[utoipa::path(
    post,
    path = "/v1/calls",
    operation_id = "sendCall",
    request_body = protocol::Call,
    responses(
        (status = 200, description = "The external system's answer, with the credential struck from it.", body = protocol::Answer),
        (status = 502, description = "Nothing was sent: the call was not recorded, or it could not be sent.", body = protocol::Error),
    ),
)]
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
