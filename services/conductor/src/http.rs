//! What every HTTP adapter of conductor shares: the error answers, the bearer credential, the
//! request of a run's call, and the limit on the size of any request body it reads.

use axum::Json;
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::governance::{Endpoint, Method};
use crate::ids::{ProjectId, RunId};

/// The largest request body conductor reads; anything larger is refused before it is parsed.
pub const BODY_LIMIT_BYTES: usize = 128 * 1024;

/// What went wrong, in the platform API's own words.
// Unlike `protocol::Error`, it accepts fields it does not know, so a field added later is not a
// breaking change for the apps that read it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Error, examples(json!({"error": "the approval was already answered"})))]
pub struct PlatformError {
    pub error: String,
}

/// An error of the platform API.
pub fn platform_error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(PlatformError {
            error: message.into(),
        }),
    )
        .into_response()
}

/// An error of an internal API.
pub fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(protocol::Error {
            error: message.into(),
        }),
    )
        .into_response()
}

/// The request for one exact call of a run, for the work `sandbox` gets.
pub fn request(project: &ProjectId, run: &RunId, endpoint: &Endpoint) -> protocol::Request {
    protocol::Request {
        project_id: project.to_string(),
        run_id: run.to_string(),
        connector: endpoint.connector.clone(),
        endpoint: endpoint.name.clone(),
        method: endpoint.method.as_str().to_owned(),
        path: endpoint.path.clone(),
    }
}

/// The project, run and endpoint a request names; `None` when any of them is malformed.
pub fn parse_request(request: &protocol::Request) -> Option<(ProjectId, RunId, Endpoint)> {
    Some((
        ProjectId::parse(&request.project_id).ok()?,
        RunId::parse(&request.run_id).ok()?,
        Endpoint {
            connector: request.connector.clone(),
            name: request.endpoint.clone(),
            method: Method::parse(&request.method)?,
            path: request.path.clone(),
        },
    ))
}

/// The credential a request carries as `Authorization: Bearer <credential>`.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .filter(|credential| !credential.is_empty())
}

/// A failure the caller cannot fix; its cause stays inside conductor.
pub fn internal() -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
}

#[cfg(test)]
pub mod contract {
    //! Contract tests: a wire type reads and writes every example of its schema unchanged.

    use serde::Serialize;
    use serde::de::DeserializeOwned;

    pub fn round_trips<T: DeserializeOwned + Serialize>(file: &str, name: &str) {
        if let Err(failure) = schema::round_trip::<T>(file, name) {
            panic!("{failure}");
        }
    }
}
