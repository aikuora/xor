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

    use std::path::{Path, PathBuf};

    use schema::Schemas;
    use serde::Serialize;
    use serde::de::DeserializeOwned;
    use serde_json::Value;

    pub fn contract(relative: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../contracts")
            .join(relative)
    }

    /// Every example of the schema `name` in `file`, each round-tripped through `T`.
    pub fn round_trips<T: DeserializeOwned + Serialize>(file: &str, name: &str) {
        let path = contract(file);
        let pointer = format!("#/components/schemas/{name}");
        let schema = Schemas::default().resolve(&path, &pointer).unwrap();
        let examples = schema["examples"].as_array().unwrap();
        assert_ne!(examples.len(), 0);
        for example in examples {
            let typed: T = serde_json::from_value(example.clone()).unwrap();
            let written: Value = serde_json::to_value(&typed).unwrap();
            assert_eq!(&written, example, "{file} {name}");
        }
    }
}
