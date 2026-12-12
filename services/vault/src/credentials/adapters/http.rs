//! The credential API `egress` calls, one credential per request.

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use protocol::{Credential, CredentialRequest, Error};

use super::super::application::open_credential;
use super::configured::ConfiguredCredentials;

/// The largest request vault reads.
const BODY_LIMIT_BYTES: usize = 16 * 1024;

pub fn router(source: ConfiguredCredentials) -> Router {
    Router::new()
        .route("/v1/credentials", post(credential_handler))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
        .with_state(source)
}

async fn credential_handler(
    State(source): State<ConfiguredCredentials>,
    Json(body): Json<CredentialRequest>,
) -> Response {
    match open_credential(&source, &body.request.connector) {
        Some(credential) => Json(Credential {
            secret: credential.reveal().to_owned(),
        })
        .into_response(),
        None => (
            StatusCode::NOT_FOUND,
            Json(Error {
                error: "the connector has no credential".to_owned(),
            }),
        )
            .into_response(),
    }
}
