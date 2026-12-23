//! Egress's OIDC endpoints, where `conductor` asks about a project's trusted provider and has a
//! code exchanged with the project's client secret, which never leaves egress.

use std::sync::Arc;

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, FromRef, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use protocol::{Error, OidcProvider, OidcProviderRequest, OidcToken, OidcTokenRequest};
use serde::de::DeserializeOwned;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::super::application::{Oidc, OidcError};
use super::super::domain::Exchange;
use super::super::ports::Clock;
use super::providers::ProviderLinks;
use super::vault::VaultSecrets;

/// The largest request egress reads on these routes.
const BODY_LIMIT_BYTES: usize = 16 * 1024;

/// The OIDC requests `egress` serves with: the providers, `vault` and a clock, the system's or a
/// test's.
pub type OidcPorts = Oidc<ProviderLinks, VaultSecrets, Box<dyn Clock>>;

/// The OIDC routes, in any state that holds the OIDC requests' ports.
pub fn router<S>() -> OpenApiRouter<S>
where
    Arc<OidcPorts>: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    OpenApiRouter::new()
        .routes(routes!(provider_handler))
        .routes(routes!(token_handler))
        .layer(DefaultBodyLimit::max(BODY_LIMIT_BYTES))
}

fn error(status: StatusCode, message: impl Into<String>) -> Response {
    let body = Error {
        error: message.into(),
    };
    (status, Json(body)).into_response()
}

/// The body read as `T`: 413 when it is over the limit, which axum refuses before reading it, and
/// 400 when it is not one `T`.
fn json<T: DeserializeOwned>(body: Result<Bytes, BytesRejection>) -> Result<T, Response> {
    let body = body.map_err(|rejection| match rejection.status() {
        StatusCode::PAYLOAD_TOO_LARGE => {
            error(StatusCode::PAYLOAD_TOO_LARGE, "the body is too large")
        }
        _ => error(StatusCode::BAD_REQUEST, "the body cannot be read"),
    })?;
    serde_json::from_slice(&body)
        .map_err(|_| error(StatusCode::BAD_REQUEST, "the body is not one such request"))
}

fn invalid() -> Response {
    error(StatusCode::BAD_REQUEST, "a value is outside its limits")
}

fn refused(failure: &OidcError) -> Response {
    let status = match failure {
        OidcError::NotSigned => StatusCode::FORBIDDEN,
        OidcError::NotConfigured => StatusCode::NOT_FOUND,
        OidcError::NoSecret => StatusCode::CONFLICT,
        OidcError::Refused => StatusCode::UNPROCESSABLE_ENTITY,
        OidcError::Discovery(_) | OidcError::Unavailable | OidcError::KeysOnly => {
            StatusCode::BAD_GATEWAY
        }
    };
    error(status, failure.to_string())
}

/// Whether `text` is within the contract's limits for a text of at most `most` characters.
fn within(text: &str, most: usize) -> bool {
    (1..=most).contains(&text.chars().count())
}

/// A trusted provider's key set, and its authorization and token endpoints when a project admin
/// may sign in through it, read at its configured base URL, or its key set at its configured
/// origin.
#[utoipa::path(
    post,
    path = "/v1/oidc/provider",
    operation_id = "readProvider",
    request_body = OidcProviderRequest,
    security(("conductor" = [])),
    responses(
        (status = 200, description = "The provider's key set, and its authorization and token endpoints for a provider a project admin may sign in through; only its key set for a provider configured with its key set at another origin.", body = OidcProvider),
        (status = 400, description = "Not one request of the contract.", body = Error),
        (status = 404, description = "The issuer is not a provider egress is configured to reach.", body = Error),
        (status = 413, description = "Over 16 KiB.", body = Error),
        (status = 502, description = "The provider could not be reached or answered something else; its discovery document named another issuer, an endpoint at another origin than its issuer, or a key set at another origin than the one configured for it; or nothing usable is kept and it was asked less than a minute ago.", body = Error),
        (status = 401, description = "No key, or one that is not conductor's; nothing is read or sent.", body = Error),
        (status = 403, description = "The key of another of egress's pairs, never conductor's to egress; nothing is read or sent.", body = Error),
    ),
)]
async fn provider_handler(
    State(oidc): State<Arc<OidcPorts>>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let asked: OidcProviderRequest = match json(body) {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let kid_fits = asked
        .kid
        .as_deref()
        .is_none_or(|kid| within(kid, protocol::KID_MAX_CHARS));
    if !within(&asked.issuer, protocol::ISSUER_MAX_CHARS) || !kid_fits {
        return invalid();
    }
    match oidc.provider(&asked.issuer, asked.kid.as_deref()).await {
        Ok(known) => Json(OidcProvider {
            authorization_endpoint: (known.endpoints.sign_in.as_ref())
                .map(|sign_in| sign_in.authorization.clone()),
            token_endpoint: known
                .endpoints
                .sign_in
                .map(|sign_in| sign_in.token_endpoint),
            key_set: known.keys.into_document(),
        })
        .into_response(),
        Err(failure) => refused(&failure),
    }
}

/// Exchanges an authorization code at the provider's token endpoint, with the client assertion
/// `conductor` signed when it gives one, or else with the project's client secret from `vault`, and
/// answers the provider's token response.
#[utoipa::path(
    post,
    path = "/v1/oidc/token",
    operation_id = "exchangeCode",
    request_body = OidcTokenRequest,
    security(("conductor" = [])),
    responses(
        (status = 200, description = "The provider's token response. With a client assertion, the grant carries `client_id`, `client_assertion_type` and the assertion, no client secret and no `Authorization`, and nothing is asked of vault.", body = OidcToken),
        (status = 400, description = "Not one request of the contract.", body = Error),
        (status = 403, description = "The key of another of egress's pairs, never conductor's to egress; or a request that is not one conductor signed for this code exchange, with a key egress knows, within its time, naming its project and issuer. Nothing is asked of vault or the provider.", body = Error),
        (status = 404, description = "The issuer is not a provider egress is configured to reach.", body = Error),
        (status = 409, description = "The project has no client secret for this provider.", body = Error),
        (status = 413, description = "Over 16 KiB.", body = Error),
        (status = 422, description = "The provider refused the code exchange.", body = Error),
        (status = 502, description = "The provider or vault could not be reached or answered something else, or the provider could not be believed, or is believed only for its key set.", body = Error),
        (status = 401, description = "No key, or one that is not conductor's; nothing is read or sent.", body = Error),
    ),
)]
async fn token_handler(
    State(oidc): State<Arc<OidcPorts>>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let asked: OidcTokenRequest = match json(body) {
        Ok(asked) => asked,
        Err(refusal) => return refusal,
    };
    let exchange = Exchange {
        project_id: asked.project_id,
        issuer: asked.issuer,
        client_id: asked.client_id,
        code: asked.code,
        verifier: asked.verifier,
        redirect_uri: asked.redirect_uri,
        request: asked.request,
        client_assertion: asked.client_assertion,
    };
    if !exchange.is_valid() {
        return invalid();
    }
    match oidc.exchange(&exchange, protocol::unix_now()).await {
        Ok(response) => Json(OidcToken { response }).into_response(),
        Err(failure) => refused(&failure),
    }
}
