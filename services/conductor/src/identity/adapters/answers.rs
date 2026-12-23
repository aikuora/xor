//! What every route of the governance API shares: the ports its use cases are served with, the
//! sign-in cookie it sets, the project admin a request's governance token names, and the answer of
//! a sign-in that cannot start.

use axum::http::header::{COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{AppendHeaders, IntoResponse, Response};

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{FromRequestParts, RawPathParams};
use axum::http::request::Parts;
use serde::de::DeserializeOwned;

use crate::http::{bearer, internal, json_body, json_typed, platform_error};
use crate::ids::ProjectId;
use crate::platform::Platform;
use crate::record::PgRecord;
use crate::tenancy::PgTenancy;

use super::super::application::{
    Admin, GovernorRefusal, Ports, StartRefusal, governor as token_governor,
};
use super::super::domain::{Cookie, SIGN_IN_SECONDS};
use super::egress::EgressApi;
use super::oidc::Oidc;
use super::postgres::PgIdentity;

pub const SIGN_IN_COOKIE: &str = "__Host-xor_sign_in";
/// The relying party, which holds nothing.
const RELYING: Oidc = Oidc;

/// The ports identity's use cases are served with.
pub fn ports(platform: &Platform) -> Ports<'_, PgIdentity, EgressApi, Oidc, PgTenancy, PgRecord> {
    Ports {
        store: &platform.identity,
        providers: &platform.egress,
        relying: &RELYING,
        tenants: &platform.tenancy,
        refusals: &platform.record,
    }
}

/// A `Set-Cookie` value: `HttpOnly` and `Secure`, for the whole platform; `max_age` 0 removes it.
pub fn set_cookie(name: &str, value: &str, max_age: u32, same_site: &str) -> String {
    format!("{name}={value}; Path=/; Max-Age={max_age}; HttpOnly; Secure; SameSite={same_site}")
}

/// The sign-in cookie, sent on the provider's cross-site return, so `Lax`.
pub fn sign_in_cookie(cookie: &Cookie) -> String {
    set_cookie(SIGN_IN_COOKIE, &cookie.value(), SIGN_IN_SECONDS, "Lax")
}

/// The answer of a request that started a sign-in: the cookie, then `body`.
pub fn started(cookie: &Cookie, status: StatusCode, body: impl IntoResponse) -> Response {
    (
        status,
        AppendHeaders([(SET_COOKIE, sign_in_cookie(cookie))]),
        body,
    )
        .into_response()
}

/// The answer of a sign-in that cannot start.
pub fn start_refusal(refusal: &StartRefusal) -> Response {
    let status = match refusal {
        StartRefusal::Untrusted(_)
        | StartRefusal::Invitation
        | StartRefusal::NoIssuer
        | StartRefusal::Act => StatusCode::NOT_FOUND,
        StartRefusal::NotStored(_) => StatusCode::CONFLICT,
        StartRefusal::Provider | StartRefusal::Vault => StatusCode::BAD_GATEWAY,
        StartRefusal::Store(_) => return internal(),
    };
    platform_error(status, refusal.to_string())
}

/// The answer of a request refused as `refusal`: 401 without saying why, 403 for someone who is
/// not a project admin.
fn refused(refusal: &GovernorRefusal) -> Response {
    match refusal {
        GovernorRefusal::Missing => platform_error(
            StatusCode::UNAUTHORIZED,
            GovernorRefusal::Missing.to_string(),
        ),
        GovernorRefusal::NotAdmin => platform_error(StatusCode::FORBIDDEN, refusal.to_string()),
        GovernorRefusal::Store(_) => internal(),
    }
}

/// The project admin the governance token a request to `project` carries names, with no cookie
/// beside it: a browser sends its cookies to any page's request, so a request that carries one is
/// never taken as a governor's.
///
/// # Errors
///
/// 401 without a governance token that counts in that project, or with a cookie, 403 when its
/// person is no longer a project admin there.
pub async fn governor(
    platform: &Platform,
    headers: &HeaderMap,
    project: &str,
) -> Result<Admin, Response> {
    let missing = || refused(&GovernorRefusal::Missing);
    if headers.contains_key(COOKIE) {
        return Err(missing());
    }
    let (Ok(project), Some(token)) = (ProjectId::parse(project), bearer(headers)) else {
        return Err(missing());
    };
    let ports = (
        &platform.identity,
        &platform.signing.keys,
        &platform.tenancy,
    );
    let origin = platform.address.origin();
    token_governor(ports, (origin, &platform.governing), &project, token)
        .await
        .map_err(|refusal| refused(&refusal))
}

/// The project admin of a request of the governance API that changes something, by its governance
/// token, with its body of `T`, which is JSON: the credential first, so a request without one is
/// refused whatever it sends.
///
/// # Errors
///
/// As `governor`, and 415 when not JSON, 400 when not one `T`, 413 when too large.
pub async fn governed<T: DeserializeOwned>(
    platform: &Platform,
    headers: &HeaderMap,
    project: &str,
    body: Result<Bytes, BytesRejection>,
) -> Result<(Admin, T), Response> {
    let admin = governor(platform, headers, project).await?;
    json_typed(headers)?;
    let asked = json_body(body)?;
    Ok((admin, asked))
}

/// The project admin of a request of the project its path names as `project_id`, by its
/// governance token, checked again on every request; a request without one is answered with why.
pub struct Governor(pub Admin);

impl FromRequestParts<Platform> for Governor {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, platform: &Platform) -> Result<Self, Response> {
        let project = path_project(parts, platform).await?;
        governor(platform, &parts.headers, &project).await.map(Self)
    }
}

/// The project a request's path names as `project_id`, empty when it names none.
pub async fn path_project(parts: &mut Parts, platform: &Platform) -> Result<String, Response> {
    let params = RawPathParams::from_request_parts(parts, platform)
        .await
        .map_err(IntoResponse::into_response)?;
    Ok(params
        .iter()
        .find_map(|(name, value)| (name == "project_id").then(|| value.to_owned()))
        .unwrap_or_default())
}
