//! What every HTTP adapter of vault shares: the error answers, the caller a request comes from, and
//! reading a JSON body within its limit.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::de::DeserializeOwned;

use crate::callers::{Caller, Refusal};
use crate::vault::Vault;

/// An error of the credential contract.
pub fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(protocol::Error {
            error: message.into(),
        }),
    )
        .into_response()
}

/// A failure the caller cannot fix; its cause stays inside vault.
pub fn internal() -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
}

/// The body of a request, or the answer to one axum could not read: 413 when it is over its
/// route's limit, which axum refuses before reading it, 400 otherwise.
pub fn read(body: Result<Bytes, BytesRejection>) -> Result<Bytes, Response> {
    body.map_err(|rejection| match rejection.status() {
        StatusCode::PAYLOAD_TOO_LARGE => too_large(),
        _ => error(StatusCode::BAD_REQUEST, "the body cannot be read"),
    })
}

pub fn too_large() -> Response {
    error(StatusCode::PAYLOAD_TOO_LARGE, "the body is too large")
}

/// The service key a request carries as `Authorization: Bearer <key>`.
fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .filter(|key| !key.is_empty())
}

/// Lets a request through only from `expected`: anyone without a known key gets 401, another
/// caller 403.
pub async fn admit(vault: &Vault, headers: &HeaderMap, expected: Caller) -> Result<(), Response> {
    crate::callers::admit(&vault.hasher, &vault.callers, bearer(headers), expected)
        .await
        .map_err(|refusal| match refusal {
            Refusal::Anonymous => error(StatusCode::UNAUTHORIZED, "no known service key"),
            Refusal::Other => error(StatusCode::FORBIDDEN, "this route answers another caller"),
            Refusal::Store(_) => internal(),
        })
}

/// The body read as `T`: 413 when it is over its route's limit, 400 when it is not one `T`.
pub fn json<T: DeserializeOwned>(body: Result<Bytes, BytesRejection>) -> Result<T, Response> {
    serde_json::from_slice(&read(body)?)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "the body is not one such request"))
}
