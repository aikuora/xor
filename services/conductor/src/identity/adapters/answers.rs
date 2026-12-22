//! What every route of `console`'s sign-in and acts shares: the ports its use cases are served
//! with, the cookies it sets, the project admin a request's session cookie names, and the answer
//! of a sign-in that cannot start.

use axum::http::header::{AUTHORIZATION, SET_COOKIE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{AppendHeaders, IntoResponse, Response};

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{FromRequestParts, RawPathParams};
use axum::http::request::Parts;
use serde::de::DeserializeOwned;

use crate::http::{cookie, from_console, internal, json_body, platform_error};
use crate::ids::ProjectId;
use crate::platform::Platform;
use crate::record::PgRecord;
use crate::tenancy::PgTenancy;

use super::super::application::{Admin, Ports, SessionRefusal, StartRefusal, admin};
use super::super::domain::{Cookie, SIGN_IN_SECONDS};
use super::egress::EgressApi;
use super::oidc::Oidc;
use super::postgres::PgIdentity;

pub const SIGN_IN_COOKIE: &str = "__Host-xor_sign_in";
pub const SESSION_COOKIE: &str = "__Host-xor_session";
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

/// The project admin whose session cookie a request to `project`'s console carries, and no
/// `Authorization` with it, so a token an app holds never acts in `console`.
///
/// # Errors
///
/// 401 without a session of that project or with `Authorization`, 403 when its person is not a
/// project admin there.
pub async fn project_admin(
    platform: &Platform,
    headers: &HeaderMap,
    project: &str,
) -> Result<Admin, Response> {
    let missing = || {
        platform_error(
            StatusCode::UNAUTHORIZED,
            SessionRefusal::Missing.to_string(),
        )
    };
    if headers.contains_key(AUTHORIZATION) {
        return Err(missing());
    }
    let project = ProjectId::parse(project).map_err(|_| missing())?;
    let held = cookie(headers, SESSION_COOKIE).and_then(Cookie::parse);
    admin(&platform.identity, &platform.tenancy, &project, held)
        .await
        .map_err(|refusal| match refusal {
            SessionRefusal::Missing => missing(),
            SessionRefusal::NotAdmin => platform_error(StatusCode::FORBIDDEN, refusal.to_string()),
            SessionRefusal::Store(_) => internal(),
        })
}

/// The body of a console request that changes something, once it came from the platform's own
/// console as JSON.
///
/// # Errors
///
/// 403 from another origin, 415 when not JSON, 400 when not one `T`, 413 when too large.
pub fn console_body<T: DeserializeOwned>(
    platform: &Platform,
    headers: &HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Result<T, Response> {
    from_console(headers, platform.console.address.origin())?;
    json_body(body)
}

/// The answer of a sign-in that cannot start.
pub fn start_refusal(refusal: &StartRefusal) -> Response {
    let status = match refusal {
        StartRefusal::Untrusted(_) | StartRefusal::Invitation => StatusCode::NOT_FOUND,
        StartRefusal::NotStored(_) => StatusCode::CONFLICT,
        StartRefusal::Provider | StartRefusal::Vault => StatusCode::BAD_GATEWAY,
        StartRefusal::Store(_) => return internal(),
    };
    platform_error(status, refusal.to_string())
}

/// The project admin of a request of the project's console that changes something, once it came
/// from the platform's own console with a body of `T`.
pub async fn console_admin<T: DeserializeOwned>(
    platform: &Platform,
    headers: &HeaderMap,
    project: &str,
    body: Result<Bytes, BytesRejection>,
) -> Result<(Admin, T), Response> {
    let asked = console_body(platform, headers, body)?;
    let admin = project_admin(platform, headers, project).await?;
    Ok((admin, asked))
}

/// The project admin of a request of the project its path names as `project_id`, checked again on
/// every request; a request without one is answered with why.
pub struct ProjectAdmin(pub Admin);

impl FromRequestParts<Platform> for ProjectAdmin {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, platform: &Platform) -> Result<Self, Response> {
        let project = path_project(parts, platform).await?;
        project_admin(platform, &parts.headers, &project)
            .await
            .map(Self)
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
