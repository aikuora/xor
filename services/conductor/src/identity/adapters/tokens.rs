//! The platform API's routes of the token exchange: an app trades its end user's ID token for a
//! platform token (RFC 8693), signs its person out (RFC 7009), and anyone reads the public keys
//! that check platform tokens.

use axum::extract::{FromRequest, Request, State};
use axum::http::header::{AUTHORIZATION, CACHE_CONTROL, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{AppendHeaders, IntoResponse, Response};
use axum::{Form, Json};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::internal;
use crate::ids::ProjectId;
use crate::platform::Platform;
use crate::tenancy::PgTenancy;

use super::super::application::{ExchangeError, Issuing, TokenPorts, exchange, revoke};
use super::super::domain::{
    ACCESS_TOKEN_TYPE, AppCredentials, GRANT_TYPE, ID_TOKEN_TYPE, OAuthError, TokenLifetime,
};
use super::super::ports::Signer;
use super::answers::path_project;
use super::egress::EgressApi;
use super::jwt::{ProviderTokens, TokenKeys};
use super::postgres::PgIdentity;

/// The challenge of an app that did not authenticate (RFC 6749, section 5.2).
const BASIC_CHALLENGE: &str = "Basic realm=\"platform\"";
/// No answer of the exchange is kept by any cache (RFC 6749, section 5.1).
const NO_STORE: (axum::http::HeaderName, &str) = (CACHE_CONTROL, "no-store");

/// How platform tokens are signed and how long each lasts, as the operator configured them.
#[derive(Clone)]
pub struct Signing {
    pub keys: TokenKeys,
    pub lifetime: TokenLifetime,
}

/// The token exchange's form (RFC 8693, section 2.1), with nothing else.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = TokenRequest, examples(json!({
    "grant_type": "urn:ietf:params:oauth:grant-type:token-exchange",
    "subject_token": "header.claims.signature",
    "subject_token_type": "urn:ietf:params:oauth:token-type:id_token"
})))]
pub struct TokenRequestBody {
    #[schema(schema_with = grant_types)]
    pub grant_type: String,
    /// The end user's ID token, as their provider made it for the app.
    #[schema(min_length = 1)]
    pub subject_token: String,
    #[schema(schema_with = id_token_types)]
    pub subject_token_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(schema_with = access_token_types)]
    pub requested_token_type: Option<String>,
}

fn grant_types() -> utoipa::openapi::schema::Object {
    protocol::one_of(&[GRANT_TYPE])
}

fn id_token_types() -> utoipa::openapi::schema::Object {
    protocol::one_of(&[ID_TOKEN_TYPE])
}

fn access_token_types() -> utoipa::openapi::schema::Object {
    protocol::one_of(&[ACCESS_TOKEN_TYPE])
}

/// A platform token, answered once and kept nowhere, and the seconds it lasts.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = IssuedToken, examples(json!({
    "access_token": "header.claims.signature",
    "issued_token_type": "urn:ietf:params:oauth:token-type:access_token",
    "token_type": "Bearer",
    "expires_in": 900
})))]
pub struct IssuedTokenBody {
    pub access_token: String,
    #[schema(schema_with = access_token_types)]
    pub issued_token_type: String,
    #[schema(schema_with = bearer_types)]
    pub token_type: String,
    #[schema(minimum = 1, maximum = 3600)]
    pub expires_in: i64,
}

fn bearer_types() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["Bearer"])
}

/// Why the exchange or a revocation was refused, in RFC 6749's words, never saying more.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = TokenError, examples(json!({"error": "invalid_grant"})))]
pub struct TokenErrorBody {
    #[schema(schema_with = token_errors)]
    pub error: String,
}

fn token_errors() -> utoipa::openapi::schema::Object {
    protocol::one_of(&[
        "invalid_request",
        "unsupported_grant_type",
        "invalid_grant",
        "invalid_client",
        "temporarily_unavailable",
    ])
}

/// A revocation's form (RFC 7009, section 2.1): the platform token whose person signs out.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = RevokeRequest, examples(json!({
    "token": "header.claims.signature",
    "token_type_hint": "access_token"
})))]
pub struct RevokeRequestBody {
    #[schema(min_length = 1)]
    pub token: String,
    /// Taken, and not needed: the platform issues one kind of token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_type_hint: Option<String>,
}

/// A public key that checks platform tokens (RFC 8037), named by its RFC 7638 thumbprint.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = TokenKey, examples(json!({
    "kty": "OKP", "crv": "Ed25519", "x": "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo",
    "alg": "EdDSA", "use": "sig", "kid": "kPrK_qmxVWaYVA9wwBF6Iuo3vVzz7TxHCTwXBygrS4k"
})))]
pub struct TokenKeyBody {
    #[schema(schema_with = okp)]
    pub kty: String,
    #[schema(schema_with = ed25519)]
    pub crv: String,
    pub x: String,
    #[schema(schema_with = eddsa)]
    pub alg: String,
    #[serde(rename = "use")]
    #[schema(schema_with = signature)]
    pub key_use: String,
    pub kid: String,
}

pub(super) fn okp() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["OKP"])
}

pub(super) fn ed25519() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["Ed25519"])
}

pub(super) fn eddsa() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["EdDSA"])
}

pub(super) fn signature() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["sig"])
}

/// The keys that check platform tokens, as a JWK Set (RFC 7517): the one that signs, and the one
/// being retired while its tokens may still be checked.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = TokenKeys, examples(json!({"keys": [{
    "kty": "OKP", "crv": "Ed25519", "x": "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo",
    "alg": "EdDSA", "use": "sig", "kid": "kPrK_qmxVWaYVA9wwBF6Iuo3vVzz7TxHCTwXBygrS4k"
}]})))]
pub struct TokenKeysBody {
    pub keys: Vec<TokenKeyBody>,
}

/// The platform API's routes of the token exchange.
pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(token_handler))
        .routes(routes!(revoke_handler))
        .routes(routes!(keys_handler))
}

/// The ports the exchange is served with.
fn ports(
    platform: &Platform,
) -> TokenPorts<'_, PgIdentity, EgressApi, ProviderTokens, TokenKeys, PgTenancy> {
    TokenPorts {
        store: &platform.identity,
        providers: &platform.egress,
        id_tokens: &ProviderTokens,
        signer: &platform.signing.keys,
        apps: &platform.tenancy,
    }
}

pub fn issuing(platform: &Platform) -> Issuing<'_> {
    Issuing {
        origin: platform.console.address.origin(),
        lifetime: platform.signing.lifetime,
    }
}

/// The app's HTTP Basic a request carries.
fn app(headers: &HeaderMap) -> Option<AppCredentials> {
    AppCredentials::from_basic(headers.get(AUTHORIZATION)?.to_str().ok()?)
}

/// The answer of a refused exchange or revocation, which no cache keeps.
fn refused(error: OAuthError) -> Response {
    let body = Json(TokenErrorBody {
        error: error.as_str().to_owned(),
    });
    match error {
        OAuthError::InvalidClient => (
            StatusCode::UNAUTHORIZED,
            AppendHeaders([NO_STORE, (WWW_AUTHENTICATE, BASIC_CHALLENGE)]),
            body,
        )
            .into_response(),
        _ => (StatusCode::BAD_REQUEST, AppendHeaders([NO_STORE]), body).into_response(),
    }
}

fn failed(error: &ExchangeError) -> Response {
    match error {
        ExchangeError::Refused(refusal) => refused(*refusal),
        ExchangeError::Unavailable => (
            StatusCode::BAD_GATEWAY,
            AppendHeaders([NO_STORE]),
            Json(TokenErrorBody {
                error: "temporarily_unavailable".to_owned(),
            }),
        )
            .into_response(),
        ExchangeError::Unsigned | ExchangeError::Store(_) => internal(),
    }
}

/// An app's request to a token route: the project its path names, the app's HTTP Basic, and the
/// fields of its form, none when the body is not one, which the route then refuses as not its form
/// once the app authenticated. A path naming no project refuses the app as none of its.
pub struct AppRequest {
    project: ProjectId,
    app: Option<AppCredentials>,
    form: Vec<(String, String)>,
}

impl FromRequest<Platform> for AppRequest {
    type Rejection = Response;

    async fn from_request(request: Request, platform: &Platform) -> Result<Self, Response> {
        let (mut parts, body) = request.into_parts();
        let project = path_project(&mut parts, platform).await?;
        let project = ProjectId::parse(&project).map_err(|_| refused(OAuthError::InvalidClient))?;
        let app = app(&parts.headers);
        let form =
            Form::<Vec<(String, String)>>::from_request(Request::from_parts(parts, body), platform)
                .await
                .map_or_else(|_| Vec::new(), |Form(fields)| fields);
        Ok(Self { project, app, form })
    }
}

/// Trades the end user's ID token, which their provider made for the app, for a platform token of
/// their person in the project, who is added the first time. The app authenticates with HTTP Basic
/// (RFC 6749, section 2.3.1). The token lasts at most the operator's lifetime, never past the ID
/// token's own expiry, and no refresh token comes with it: the app trades again before it expires.
/// A refused token is `invalid_grant`, which never says why.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/token",
    operation_id = "exchangeToken",
    params(("project_id" = String, Path, format = "uuid")),
    request_body(content = TokenRequestBody, content_type = "application/x-www-form-urlencoded"),
    security(("app" = [])),
    responses(
        (status = 200, description = "A platform token of the person; no cache keeps it.", body = IssuedTokenBody),
        (status = 400, description = "Not the exchange's form (`invalid_request`), another grant (`unsupported_grant_type`), or an ID token that trades for nothing (`invalid_grant`).", body = TokenErrorBody),
        (status = 401, description = "No HTTP Basic of an app the project lists, or another app's secret (`invalid_client`).", body = TokenErrorBody),
        (status = 502, description = "The provider's keys cannot be reached now (`temporarily_unavailable`).", body = TokenErrorBody),
    ),
)]
async fn token_handler(State(platform): State<Platform>, asked: AppRequest) -> Response {
    let project = &asked.project;
    match exchange(
        &ports(&platform),
        issuing(&platform),
        project,
        (asked.app, &asked.form),
    )
    .await
    {
        Ok(issued) => (
            AppendHeaders([NO_STORE]),
            Json(IssuedTokenBody {
                access_token: issued.token,
                issued_token_type: ACCESS_TOKEN_TYPE.to_owned(),
                token_type: "Bearer".to_owned(),
                expires_in: issued.expires_in,
            }),
        )
            .into_response(),
        Err(error) => failed(&error),
    }
}

/// Signs out the person of the platform token the form names, once its signature, issuer and
/// project check and it was traded through this app, expired or not: every platform token of
/// theirs issued until now stops, in every app of the project, and so does every ID token of
/// theirs issued until now. It answers 200 whatever the token was (RFC 7009, section 2.2).
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/token/revoke",
    operation_id = "revokeToken",
    params(("project_id" = String, Path, format = "uuid")),
    request_body(content = RevokeRequestBody, content_type = "application/x-www-form-urlencoded"),
    security(("app" = [])),
    responses(
        (status = 200, description = "Whatever the token was."),
        (status = 400, description = "Not a revocation's form (`invalid_request`).", body = TokenErrorBody),
        (status = 401, description = "No HTTP Basic of an app the project lists, or another app's secret (`invalid_client`).", body = TokenErrorBody),
    ),
)]
async fn revoke_handler(State(platform): State<Platform>, asked: AppRequest) -> Response {
    let ports = ports(&platform);
    match revoke(
        &ports,
        issuing(&platform),
        &asked.project,
        (asked.app, &asked.form),
    )
    .await
    {
        Ok(()) => (StatusCode::OK, AppendHeaders([NO_STORE])).into_response(),
        Err(error) => failed(&error),
    }
}

/// The public keys that check platform tokens, as a JWK Set, without a session.
#[utoipa::path(
    get,
    path = "/v1/token/keys",
    operation_id = "readTokenKeys",
    responses(
        (status = 200, description = "Each key kept, by its RFC 7638 thumbprint.", body = TokenKeysBody),
    ),
)]
async fn keys_handler(State(platform): State<Platform>) -> Response {
    Json(platform.signing.keys.published()).into_response()
}
