//! The credential API `egress` calls, one credential per request.

use axum::{
    Json,
    extract::{DefaultBodyLimit, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use protocol::{Credential, CredentialRequest, Error};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::super::application::open_credential;
use super::configured::ConfiguredCredentials;

/// The largest request vault reads.
const BODY_LIMIT_BYTES: usize = 16 * 1024;

pub fn router() -> OpenApiRouter<ConfiguredCredentials> {
    OpenApiRouter::new()
        .routes(routes!(credential_handler))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
}

/// Gives the credential of the request's connector.
#[utoipa::path(
    post,
    path = "/v1/credentials",
    operation_id = "openCredential",
    request_body = CredentialRequest,
    responses(
        (status = 200, description = "The connector's credential.", body = Credential),
        (status = 404, description = "The connector has no credential.", body = Error),
    ),
)]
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
