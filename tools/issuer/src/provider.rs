//! The provider port, as an OIDC provider's: its discovery document, its key set, the
//! authorization endpoint, which signs in with no password the person `login_hint` names, and the
//! token endpoint, which takes only the engine's client assertion and answers an RS256 ID token
//! whose `xor_project_admin` names the person's projects.

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::header::{AUTHORIZATION, LOCATION};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::people::Given;
use crate::{Issuer, random, unix_now};

/// RFC 7523's client assertion type, the only client authentication taken.
const JWT_BEARER: &str = "urn:ietf:params:oauth:client-assertion-type:jwt-bearer";
/// The digits of a percent-encoded byte.
const HEX: &[u8; 16] = b"0123456789ABCDEF";
/// How long an ID token lasts.
const ID_TOKEN_SECONDS: i64 = 300;

/// The routes of the provider port over `issuer`.
pub fn router(issuer: Arc<Issuer>) -> Router {
    Router::new()
        .route("/.well-known/openid-configuration", get(discovery))
        .route("/keys", get(keys))
        .route("/authorize", get(authorize))
        .route("/token", post(token))
        .with_state(issuer)
}

async fn discovery(State(issuer): State<Arc<Issuer>>) -> Response {
    let at = &issuer.url;
    Json(json!({
        "issuer": at,
        "authorization_endpoint": format!("{at}/authorize"),
        "token_endpoint": issuer.token_endpoint(),
        "jwks_uri": format!("{at}/keys"),
        "response_types_supported": ["code"],
        "grant_types_supported": ["authorization_code"],
        "subject_types_supported": ["public"],
        "scopes_supported": ["openid"],
        "id_token_signing_alg_values_supported": ["RS256"],
        "token_endpoint_auth_methods_supported": ["private_key_jwt"],
        "token_endpoint_auth_signing_alg_values_supported": ["EdDSA"],
        "code_challenge_methods_supported": ["S256"],
        "claims_supported": ["iss", "sub", "aud", "azp", "nonce", "auth_time", "iat", "exp",
            "xor_project_admin"]
    }))
    .into_response()
}

async fn keys(State(issuer): State<Arc<Issuer>>) -> Response {
    Json(issuer.signing.key_set()).into_response()
}

/// An authorization request (OIDC Core, section 3.1.2.1), with PKCE (RFC 7636).
#[derive(Deserialize)]
struct Asked {
    client_id: Option<String>,
    redirect_uri: Option<String>,
    response_type: Option<String>,
    state: Option<String>,
    nonce: Option<String>,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
    login_hint: Option<String>,
    prompt: Option<String>,
    max_age: Option<String>,
}

impl Asked {
    /// Whether it asks the person to authenticate again now.
    fn fresh(&self) -> bool {
        let login = self
            .prompt
            .as_deref()
            .is_some_and(|prompt| prompt.split(' ').any(|value| value == "login"));
        login || self.max_age.as_deref() == Some("0")
    }

    /// Its S256 challenge, the only method taken.
    fn challenge(&self) -> Option<&str> {
        let s256 = self.code_challenge_method.as_deref() == Some("S256");
        self.code_challenge
            .as_deref()
            .filter(|challenge| s256 && !challenge.is_empty())
    }
}

/// Where the browser goes back to: the client's redirect address with `pairs` and the request's
/// `state`.
fn back(redirect_uri: &str, state: Option<&str>, pairs: &[(&str, &str)]) -> Response {
    let mut location = redirect_uri.to_owned();
    let mut separator = if redirect_uri.contains('?') { '&' } else { '?' };
    for (name, value) in pairs
        .iter()
        .copied()
        .chain(state.map(|state| ("state", state)))
    {
        location.push(separator);
        location.push_str(name);
        location.push('=');
        location.push_str(&encoded(value));
        separator = '&';
    }
    (StatusCode::SEE_OTHER, [(LOCATION, location)]).into_response()
}

/// `value` percent-encoded but for RFC 3986's unreserved characters.
pub(crate) fn encoded(value: &str) -> String {
    let mut text = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            text.push(char::from(byte));
        } else {
            text.push('%');
            text.push(char::from(HEX[usize::from(byte >> 4)]));
            text.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
    }
    text
}

/// Signs in the person `login_hint` names, with no password, and sends the browser back to the
/// client with a code; anyone unknown or disabled goes back with `error=access_denied`. An unknown
/// client or a redirect address that is not a URL goes nowhere.
async fn authorize(State(issuer): State<Arc<Issuer>>, Query(asked): Query<Asked>) -> Response {
    let ours = asked.client_id.as_deref() == Some(issuer.engine.client_id());
    let Some(redirect_uri) = asked.redirect_uri.as_deref().filter(|uri| is_url(uri)) else {
        return (StatusCode::BAD_REQUEST, "no redirect address").into_response();
    };
    if !ours {
        return (StatusCode::BAD_REQUEST, "an unknown client").into_response();
    }
    let state = asked.state.as_deref();
    let refused = |error| back(redirect_uri, state, &[("error", error)]);
    if asked.response_type.as_deref() != Some("code") {
        return refused("unsupported_response_type");
    }
    let Some(challenge) = asked.challenge() else {
        return refused("invalid_request");
    };
    let now = unix_now();
    let subject = asked.login_hint.as_deref().unwrap_or_default();
    let Some(auth_time) = issuer.people.sign_in(subject, asked.fresh(), now) else {
        return refused("access_denied");
    };
    let Ok(code) = random() else {
        return refused("server_error");
    };
    let given = Given {
        subject: subject.to_owned(),
        redirect_uri: redirect_uri.to_owned(),
        challenge: challenge.to_owned(),
        nonce: asked.nonce.clone(),
        auth_time,
    };
    issuer.people.give(&code, given, now);
    back(redirect_uri, state, &[("code", &code)])
}

/// Whether `uri` is an http or https URL with a host.
fn is_url(uri: &str) -> bool {
    let rest = uri
        .strip_prefix("https://")
        .or_else(|| uri.strip_prefix("http://"));
    rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
}

/// A token request (RFC 6749, section 4.1.3), authenticated with a client assertion.
#[derive(Deserialize)]
struct Trade {
    grant_type: Option<String>,
    code: Option<String>,
    redirect_uri: Option<String>,
    code_verifier: Option<String>,
    client_id: Option<String>,
    client_secret: Option<String>,
    client_assertion_type: Option<String>,
    client_assertion: Option<String>,
}

/// An ID token's claims.
#[derive(Serialize)]
struct IdClaims<'a> {
    iss: &'a str,
    sub: &'a str,
    aud: &'a str,
    azp: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    nonce: Option<&'a str>,
    auth_time: i64,
    iat: i64,
    exp: i64,
    xor_project_admin: &'a [String],
}

/// An OAuth error answer (RFC 6749, section 5.2).
fn oauth_error(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({"error": error}))).into_response()
}

/// Whether the request authenticates as the engine, with its assertion alone.
fn authenticated(issuer: &Issuer, headers: &HeaderMap, asked: &Trade, now: i64) -> bool {
    let alone = asked.client_secret.is_none() && !headers.contains_key(AUTHORIZATION);
    let named = asked
        .client_id
        .as_deref()
        .is_none_or(|id| id == issuer.engine.client_id());
    let asserted = asked.client_assertion_type.as_deref() == Some(JWT_BEARER);
    let assertion = asked.client_assertion.as_deref().unwrap_or_default();
    alone && named && asserted && issuer.engine.take(assertion, now).is_ok()
}

/// Trades a code, once, for the engine with its assertion, the code's redirect address and its
/// verifier, while its person is still signed in: an ID token naming their projects.
async fn token(
    State(issuer): State<Arc<Issuer>>,
    headers: HeaderMap,
    Form(asked): Form<Trade>,
) -> Response {
    let now = unix_now();
    if asked.grant_type.as_deref() != Some("authorization_code") {
        return oauth_error(StatusCode::BAD_REQUEST, "unsupported_grant_type");
    }
    if !authenticated(&issuer, &headers, &asked, now) {
        return oauth_error(StatusCode::UNAUTHORIZED, "invalid_client");
    }
    let bound = (
        asked.redirect_uri.as_deref().unwrap_or_default(),
        asked.code_verifier.as_deref().unwrap_or_default(),
    );
    let code = asked.code.as_deref().unwrap_or_default();
    let Some(given) = issuer.people.trade(code, bound, now) else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant");
    };
    let Some(projects) = issuer.people.projects(&given.subject) else {
        return oauth_error(StatusCode::BAD_REQUEST, "invalid_grant");
    };
    let client_id = issuer.engine.client_id();
    let claims = IdClaims {
        iss: &issuer.url,
        sub: &given.subject,
        aud: client_id,
        azp: client_id,
        nonce: given.nonce.as_deref(),
        auth_time: given.auth_time,
        iat: now,
        exp: now + ID_TOKEN_SECONDS,
        xor_project_admin: &projects,
    };
    match (issuer.signing.sign(&claims), random()) {
        (Ok(id_token), Ok(access)) => Json(json!({
            "access_token": access, "token_type": "Bearer", "expires_in": ID_TOKEN_SECONDS,
            "id_token": id_token
        }))
        .into_response(),
        _ => oauth_error(StatusCode::INTERNAL_SERVER_ERROR, "server_error"),
    }
}
