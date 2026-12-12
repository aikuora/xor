//! The credential API `egress` calls, one credential per request.

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};

use super::super::application::open_credential;
use super::configured::ConfiguredCredentials;

/// The largest request vault reads.
const BODY_LIMIT_BYTES: usize = 16 * 1024;

/// The request for one exact call; vault reads only its connector.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallRequest {
    pub project_id: String,
    pub run_id: String,
    pub connector: String,
    pub method: String,
    pub path: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialRequestBody {
    pub request: CallRequest,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialBody {
    pub secret: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ErrorBody {
    pub error: String,
}

pub fn router(source: ConfiguredCredentials) -> Router {
    Router::new()
        .route("/v1/credentials", post(credential_handler))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
        .with_state(source)
}

async fn credential_handler(
    State(source): State<ConfiguredCredentials>,
    Json(body): Json<CredentialRequestBody>,
) -> Response {
    match open_credential(&source, &body.request.connector) {
        Some(credential) => Json(CredentialBody {
            secret: credential.reveal().to_owned(),
        })
        .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(ErrorBody {
                error: "the connector has no credential".to_owned(),
            }),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests;
