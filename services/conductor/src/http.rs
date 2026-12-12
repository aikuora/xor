//! What every HTTP adapter of conductor shares: the error body of its contracts, and the limit on
//! the size of any request body it reads.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use crate::governance::{Endpoint, Method};
use crate::ids::{ProjectId, RunId};

/// The largest request body conductor reads; anything larger is refused before it is parsed.
pub const BODY_LIMIT_BYTES: usize = 128 * 1024;

/// The error body every contract of conductor uses.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorBody {
    pub error: String,
}

pub fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(ErrorBody {
            error: message.into(),
        }),
    )
        .into_response()
}

/// The request for one exact call of a run, as `contracts/internal/signed-request` names it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RequestBody {
    pub project_id: String,
    pub run_id: String,
    pub connector: String,
    pub method: String,
    pub path: String,
}

impl RequestBody {
    pub fn new(project: &ProjectId, run: &RunId, endpoint: &Endpoint) -> Self {
        Self {
            project_id: project.to_string(),
            run_id: run.to_string(),
            connector: endpoint.connector.clone(),
            method: endpoint.method.as_str().to_owned(),
            path: endpoint.path.clone(),
        }
    }

    /// The project, run and endpoint it names; `None` when any of them is malformed.
    pub fn parse(&self) -> Option<(ProjectId, RunId, Endpoint)> {
        Some((
            ProjectId::parse(&self.project_id).ok()?,
            RunId::parse(&self.run_id).ok()?,
            Endpoint {
                connector: self.connector.clone(),
                method: Method::parse(&self.method)?,
                path: self.path.clone(),
            },
        ))
    }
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
