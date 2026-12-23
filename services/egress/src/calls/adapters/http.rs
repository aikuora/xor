//! Egress's endpoint, where `sandbox` sends a run's call.

use std::sync::Arc;

use axum::{
    Json,
    extract::{DefaultBodyLimit, State, rejection::JsonRejection},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::super::application::{Ports, SendError, send_call};
use super::conductor::ConductorRecorder;
use super::convert::answer_to_wire;
use super::external::Connectors;
use super::vault::VaultCredentials;

/// The ports `egress` serves with: `conductor`, `vault` and the connectors' external systems.
pub type EgressPorts = Ports<ConductorRecorder, VaultCredentials, Connectors>;

pub fn router() -> OpenApiRouter<Arc<EgressPorts>> {
    OpenApiRouter::new()
        .routes(routes!(send_handler))
        .layer(DefaultBodyLimit::max(protocol::CALL_MAX_BYTES))
}

/// Records a run's call, builds it only from the call as conductor recorded it, sends and answers
/// it; nothing is sent unless its request is one conductor signed for it, conductor recorded it,
/// and its body holds exactly the facts conductor recorded.
#[utoipa::path(
    post,
    path = "/v1/calls",
    operation_id = "sendCall",
    request_body = protocol::Call,
    responses(
        (status = 200, description = "The external system's answer, with the credential struck from it. The call left as conductor recorded it: its method, its path and its facts as its body, with egress's own `Authorization`, `Host`, `Content-Length` and `Idempotency-Key`, the step's id.", body = protocol::Answer),
        (status = 403, description = "Nothing was recorded or sent: the request is not one conductor signed for a connector call, with a key egress knows, within its time.", body = protocol::Error),
        (status = 409, description = "Nothing was sent. The body is not facts each written one way, and nothing was recorded: not a JSON object, a key given twice, a number not in its shortest form or an integer beyond 2^53 - 1 in magnitude. Or the body is not exactly the facts conductor recorded for the call, read in canonical form: another fact or value, or a field beside them, a header's name among them.", body = protocol::Error),
        (status = 413, description = "Over 146 KiB; nothing was recorded or sent.", body = protocol::Error),
        (status = 502, description = "The run gets no answer. Nothing was sent, as conductor did not record the call, since its run, its tool's uses, its Grant, its credential or its step refused it, or could not be asked, or its connector has no credential; or whether it was sent is uncertain, as the external system could not be reached or did not answer in time, and the call is recorded as uncertain, so it is never sent again; or it was sent and answered, and conductor did not take the answer as its outcome.", body = protocol::Error),
    ),
)]
async fn send_handler(
    State(ports): State<Arc<EgressPorts>>,
    call: Result<Json<protocol::Call>, JsonRejection>,
) -> Response {
    let call = match call {
        Ok(Json(call)) => call,
        Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            let over = format!("the call is over {} KiB", protocol::CALL_MAX_BYTES / 1024);
            return refused(StatusCode::PAYLOAD_TOO_LARGE, over);
        }
        Err(rejection) => return rejection.into_response(),
    };
    let asked = (call.request.as_str(), call.body);
    match send_call(&ports, asked, protocol::unix_now()).await {
        Ok(answer) => Json(answer_to_wire(answer)).into_response(),
        Err(error) => {
            let status = match error {
                SendError::NotSigned => StatusCode::FORBIDDEN,
                SendError::NotItsFacts(_) => StatusCode::CONFLICT,
                _ => StatusCode::BAD_GATEWAY,
            };
            refused(status, error.to_string())
        }
    }
}

/// An answer of `status` whose body says why the run gets no answer.
fn refused(status: StatusCode, error: String) -> Response {
    (status, Json(protocol::Error { error })).into_response()
}
