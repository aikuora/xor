//! What every HTTP adapter of conductor shares: the error answers, the bearer credential, the
//! request of a run's call, the limit on the size of any request body it reads, what every
//! request of `console` that changes something must be: from the platform's own origin, with a
//! JSON body, and the governance API's cross-origin answers.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Request, State};
use axum::http::header::{
    ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN,
    ACCESS_CONTROL_MAX_AGE, ACCESS_CONTROL_REQUEST_METHOD, AUTHORIZATION, CONTENT_TYPE, COOKIE,
    ORIGIN, VARY,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa::openapi::schema::{Object, ObjectBuilder, Type};

use crate::governance::{Endpoint, Method};
use crate::identity::Clients;
use crate::ids::{ProjectId, RunId, StepId};

/// The largest request body conductor reads; anything larger is refused before it is parsed.
pub const BODY_LIMIT_BYTES: usize = 128 * 1024;

/// What went wrong, in the platform API's own words.
// Unlike `protocol::Error`, it accepts fields it does not know, so a field added later is not a
// breaking change for the apps that read it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Error, examples(json!({"error": "the approval was already answered"})))]
pub struct PlatformError {
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(schema_with = reasons)]
    pub reason: Option<String>,
}

/// A refusal's case, named beside its words where `console` draws the cases of one status apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// A project lists the app at its issuer already.
    AppListed,
    /// The app is the project's own platform client at its issuer.
    PlatformClient,
}

impl Reason {
    const ALL: [Self; 2] = [Self::AppListed, Self::PlatformClient];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::AppListed => "app_listed",
            Self::PlatformClient => "platform_client",
        }
    }
}

fn reasons() -> Object {
    ObjectBuilder::new()
        .schema_type(Type::String)
        .enum_values(Some(Reason::ALL.map(Reason::as_str)))
        .description(Some(
            "The refusal's case, where the console draws the cases of one status apart; most \
             refusals name none.",
        ))
        .build()
}

/// Where a revocation stands: `pending` until `vault` deleted what it revoked, when that is a
/// credential, and every call recorded through it ended or was marked uncertain; then `confirmed`.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Revocation, examples(
    json!({"id": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d", "state": "pending"}),
    json!({"id": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d", "state": "confirmed"})
))]
pub struct RevocationBody {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(schema_with = revocation_states)]
    pub state: String,
}

fn revocation_states() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["pending", "confirmed"])
}

impl RevocationBody {
    pub fn new(id: &crate::ids::RevocationId, confirmed: bool) -> Self {
        Self {
            id: id.to_string(),
            state: if confirmed { "confirmed" } else { "pending" }.to_owned(),
        }
    }
}

/// The answer that there is no such revocation.
pub fn no_revocation() -> Response {
    platform_error(StatusCode::NOT_FOUND, "no such revocation")
}

/// The answer about the revocation `id`: where it stands as `found` says, if it is one.
pub fn revocation_answer(
    found: &Result<Option<bool>, crate::database::StoreError>,
    id: &crate::ids::RevocationId,
) -> Response {
    match found {
        Ok(Some(confirmed)) => Json(RevocationBody::new(id, *confirmed)).into_response(),
        Ok(None) => no_revocation(),
        Err(_) => internal(),
    }
}

/// The status of each refusal `vault` gives about a sealed credential; one it cannot give answers
/// 502, since whoever asked cannot fix it.
pub fn vault_status(error: crate::vault::VaultError) -> StatusCode {
    use crate::vault::VaultError;
    match error {
        VaultError::NotTheFormat => StatusCode::BAD_REQUEST,
        VaultError::Spent => StatusCode::CONFLICT,
        VaultError::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        VaultError::NotOpened => StatusCode::UNPROCESSABLE_ENTITY,
        VaultError::Unavailable => StatusCode::BAD_GATEWAY,
    }
}

/// An error of the platform API.
pub fn platform_error(status: StatusCode, message: impl Into<String>) -> Response {
    answer_error(status, message.into(), None)
}

/// An error of the platform API that names its case, `reason`, beside its words.
pub fn platform_refusal(
    status: StatusCode,
    message: impl Into<String>,
    reason: Reason,
) -> Response {
    answer_error(status, message.into(), Some(reason))
}

fn answer_error(status: StatusCode, error: String, reason: Option<Reason>) -> Response {
    let reason = reason.map(|reason| reason.as_str().to_owned());
    (status, Json(PlatformError { error, reason })).into_response()
}

/// An error of an internal API.
pub fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(protocol::Error {
            error: message.into(),
        }),
    )
        .into_response()
}

/// The claims of the request for the call of `sequence` a running run asked for, its step
/// `step`, to `endpoint`, which `sandbox` carries to `egress` once signed; its facts are not among
/// them, as the record answers them once it records the call.
pub fn call_claims(
    ((run, step), endpoint, sequence): ((&RunId, &StepId), &Endpoint, u32),
) -> protocol::RequestPurpose {
    protocol::RequestPurpose::Connector(protocol::CallClaims {
        run_id: run.to_string(),
        step_id: step.to_string(),
        sequence,
        connector: endpoint.connector.clone(),
        endpoint: endpoint.name.clone(),
        method: endpoint.method.as_str().to_owned(),
        path: endpoint.path.clone(),
    })
}

/// A request as the record reads it: its project, run, step, endpoint and sequence.
pub struct Named {
    pub project: ProjectId,
    pub run: RunId,
    pub step: StepId,
    pub endpoint: Endpoint,
    pub sequence: u32,
}

/// What a signed request's claims name; `None` when they name no connector call, or any of it is
/// malformed.
pub fn parse_request(claims: &protocol::RequestClaims) -> Option<Named> {
    let call = claims.call()?;
    Some(Named {
        project: ProjectId::parse(&claims.project_id).ok()?,
        run: RunId::parse(&call.run_id).ok()?,
        step: StepId::parse(&call.step_id).ok()?,
        endpoint: Endpoint {
            connector: call.connector.clone(),
            name: call.endpoint.clone(),
            method: Method::parse(&call.method)?,
            path: call.path.clone(),
        },
        sequence: call.sequence,
    })
}

/// The credential a request carries as `Authorization: Bearer <credential>`.
pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .filter(|credential| !credential.is_empty())
}

/// A failure the caller cannot fix; its cause stays inside conductor.
pub fn internal() -> Response {
    error(StatusCode::INTERNAL_SERVER_ERROR, "internal error")
}

/// The value of the cookie `name` a request carries, the first when it carries several.
pub fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find_map(|(key, value)| (key == name).then_some(value))
}

/// That a request of `console` which changes something comes from `origin`, the platform's own,
/// so no other site makes a browser send it, and carries JSON, which no plain form can send.
///
/// # Errors
///
/// 403 when its `Origin` is missing or another, 415 when its body is not JSON.
pub fn from_console(headers: &HeaderMap, origin: &str) -> Result<(), Response> {
    let sent = headers.get(ORIGIN).and_then(|value| value.to_str().ok());
    if sent != Some(origin) {
        return Err(platform_error(
            StatusCode::FORBIDDEN,
            "the request does not come from the platform's own console",
        ));
    }
    json_typed(headers)
}

/// That a request's body is JSON, which no plain form can send.
///
/// # Errors
///
/// 415 when its body is not JSON.
pub fn json_typed(headers: &HeaderMap) -> Result<(), Response> {
    let json = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .is_some_and(|media| media.trim().eq_ignore_ascii_case("application/json"));
    if json {
        Ok(())
    } else {
        Err(platform_error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "the body must be application/json",
        ))
    }
}

/// The governance API's cross-origin answers. A preflight from an origin a registered governance
/// client calls from is answered here, allowing that origin `GET` and `POST` with `authorization`
/// and `content-type` for 600 seconds, and every other answer to it allows that origin; never
/// with credentials, so a browser sends no cookie across origins and shows the page no answer to
/// one. Any other origin gets no CORS header, so its page reads nothing. Every answer varies by
/// `Origin`, so no cache gives one origin's answer to another.
pub async fn cross_origin(
    State(clients): State<Clients>,
    request: Request,
    next: Next,
) -> Response {
    let origin = request
        .headers()
        .get(ORIGIN)
        .filter(|value| {
            value
                .to_str()
                .is_ok_and(|origin| clients.allows_origin(origin))
        })
        .cloned();
    let preflight = request.method() == axum::http::Method::OPTIONS
        && request
            .headers()
            .contains_key(ACCESS_CONTROL_REQUEST_METHOD);
    let mut answer = match &origin {
        Some(_) if preflight => preflight_answer(),
        _ => next.run(request).await,
    };
    let headers = answer.headers_mut();
    if let Some(origin) = origin {
        headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    }
    headers.append(VARY, HeaderValue::from_static("origin"));
    answer
}

/// A preflight's answer: the methods and headers a governance client's page may send.
fn preflight_answer() -> Response {
    let mut answer = StatusCode::NO_CONTENT.into_response();
    let headers = answer.headers_mut();
    headers.insert(
        ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST"),
    );
    headers.insert(
        ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("authorization, content-type"),
    );
    headers.insert(ACCESS_CONTROL_MAX_AGE, HeaderValue::from_static("600"));
    answer
}

/// A request's body as axum read it, or why it could not, for `json_body` to read.
pub type Sent = Result<Bytes, BytesRejection>;

/// A request's body read as `T`.
///
/// # Errors
///
/// 413 when it is over the limit, which axum refuses before reading it, and 400 when it is not one
/// `T`.
pub fn json_body<T: DeserializeOwned>(body: Sent) -> Result<T, Response> {
    let body = body.map_err(|rejection| match rejection.status() {
        StatusCode::PAYLOAD_TOO_LARGE => {
            platform_error(StatusCode::PAYLOAD_TOO_LARGE, "the body is too large")
        }
        _ => platform_error(StatusCode::BAD_REQUEST, "the body cannot be read"),
    })?;
    serde_json::from_slice(&body)
        .map_err(|_| platform_error(StatusCode::BAD_REQUEST, "the body is not one such request"))
}

#[cfg(test)]
mod tests {
    use axum::http::HeaderValue;

    use super::*;

    const ORIGIN_SENT: &str = "https://xor.acme.example";

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.append(*name, HeaderValue::from_str(value).unwrap());
        }
        headers
    }

    #[test]
    fn a_cookie_is_found_by_its_name() {
        let sent = headers(&[("cookie", "a=1; __Host-x=two; b=3"), ("cookie", "c=4")]);
        assert_eq!(cookie(&sent, "__Host-x"), Some("two"));
        assert_eq!(cookie(&sent, "c"), Some("4"));
        assert_eq!(cookie(&sent, "x"), None);
        assert_eq!(cookie(&HeaderMap::new(), "a"), None);
    }

    #[test]
    fn a_console_request_comes_from_the_platforms_origin_with_json() {
        let json = ("content-type", "application/json; charset=utf-8");
        assert!(from_console(&headers(&[("origin", ORIGIN_SENT), json]), ORIGIN_SENT).is_ok());
        for refused in [
            headers(&[json]),
            headers(&[("origin", "https://evil.example"), json]),
            headers(&[("origin", "null"), json]),
            headers(&[("origin", "https://xor.acme.example:443"), json]),
        ] {
            let status = from_console(&refused, ORIGIN_SENT).unwrap_err().status();
            assert_eq!(status, StatusCode::FORBIDDEN, "{refused:?}");
        }
        for media in [
            "text/plain",
            "application/x-www-form-urlencoded",
            "multipart/form-data",
        ] {
            let sent = headers(&[("origin", ORIGIN_SENT), ("content-type", media)]);
            let status = from_console(&sent, ORIGIN_SENT).unwrap_err().status();
            assert_eq!(status, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{media}");
        }
    }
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
