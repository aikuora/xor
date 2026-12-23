//! Egress's model call endpoint, where `conductor` sends a session's call to its model and reads
//! the answer as it is written, one JSON line at a time.

use std::convert::Infallible;
use std::sync::Arc;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, FromRef, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use protocol::{Error, ModelCallRequest, ModelLine};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::super::application::{Answering, CallError, CallModel};
use super::super::domain::{MAX_MODEL_CALL_BYTES, parse};
use super::conductor::ConductorRecords;
use super::rig_providers::RigProviders;
use super::vault::VaultKeys;

/// The media type of the answer: one JSON object per line.
const NDJSON: &str = "application/x-ndjson";

/// The model calls `egress` serves: `conductor`'s record, `vault`'s keys and the providers.
pub type ModelPorts = CallModel<ConductorRecords, VaultKeys, RigProviders>;

/// The model call route, in any state that holds the model calls' ports.
pub fn router<S>() -> OpenApiRouter<S>
where
    Arc<ModelPorts>: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    OpenApiRouter::new()
        .routes(routes!(call_handler))
        .layer(DefaultBodyLimit::max(MAX_MODEL_CALL_BYTES))
}

/// An answer of `status` whose body says why nothing was sent.
fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(Error {
            error: message.into(),
        }),
    )
        .into_response()
}

/// Sends a session's model call to its provider and answers as it is written: each piece of text
/// and each tool the model chose, then the end, naming the call's record entry, or the failure.
/// The key is struck from every line.
#[utoipa::path(
    post,
    path = "/v1/models/calls",
    operation_id = "callModel",
    request_body = ModelCallRequest,
    security(("conductor" = [])),
    responses(
        (status = 200, description = "Recorded and sent: the answer, one line per piece of text and per tool chosen, as the provider writes them, then `end` or `failed`; the model's reasoning is never a line. A line is held back only while a form of the key may run across it, at most 64 KiB.", content_type = "application/x-ndjson", body = ModelLine),
        (status = 400, description = "Not of the contract's form: an id, a session step, a name, a model's id or a limit is outside it, or the conversation is not one a model can answer; nothing is recorded or sent.", body = Error),
        (status = 403, description = "The request is not one conductor signed for this model call, with a key egress knows, within its time, naming its project, session, session step, provider and model; nothing is recorded or sent.", body = Error),
        (status = 404, description = "egress has no address for a provider of this kind; nothing is recorded or sent.", body = Error),
        (status = 409, description = "conductor refused to record the model call; nothing is sent.", body = Error),
        (status = 413, description = "Over 8 MiB.", body = Error),
        (status = 502, description = "conductor could not be reached to record the model call; nothing is sent.", body = Error),
        (status = 401, description = "No key, or one that is not conductor's; nothing is read or sent.", body = Error),
        (status = 403, description = "The key of another of egress's pairs, never conductor's to egress; nothing is read or sent.", body = Error),
    ),
)]
async fn call_handler(
    State(models): State<Arc<ModelPorts>>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let body = match body {
        Ok(body) => body,
        Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return error(StatusCode::PAYLOAD_TOO_LARGE, "the body is too large");
        }
        Err(_) => return error(StatusCode::BAD_REQUEST, "the body cannot be read"),
    };
    let asked = match parse(&body) {
        Ok(asked) => asked,
        Err(invalid) => return error(StatusCode::BAD_REQUEST, invalid.to_string()),
    };
    // On a task of its own, so `conductor` going away never stops a call between recording it and
    // sending it.
    let now = protocol::unix_now();
    match tokio::spawn(async move { models.run(asked, now).await }).await {
        Ok(Ok(answering)) => streamed(answering),
        Ok(Err(refused)) => {
            let status = match refused {
                CallError::NotSigned => StatusCode::FORBIDDEN,
                CallError::NoAddress => StatusCode::NOT_FOUND,
                CallError::Refused(_) => StatusCode::CONFLICT,
                CallError::Unavailable(_) => StatusCode::BAD_GATEWAY,
            };
            error(status, refused.to_string())
        }
        Err(_) => error(
            StatusCode::BAD_GATEWAY,
            "the model call stopped before it was sent",
        ),
    }
}

/// The lines of `answering`, each a JSON object and a line feed, as they come.
fn streamed(answering: Answering) -> Response {
    let lines = stream::unfold(answering, |mut answering| async move {
        let line = answering.next().await?;
        let mut written = serde_json::to_vec(&line).unwrap_or_default();
        written.push(b'\n');
        Some((Ok::<_, Infallible>(written), answering))
    });
    ([(header::CONTENT_TYPE, NDJSON)], Body::from_stream(lines)).into_response()
}
