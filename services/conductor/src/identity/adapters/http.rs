//! The governance API's routes for `console`'s sign-in: a project's issuers, starting a sign-in, the
//! provider's callback, the session's person and signing out. The browser holds two cookies, each
//! `<project id>.<random value>`: `__Host-xor_sign_in` while a sign-in is under way, which travels
//! on the provider's cross-site return, and `__Host-xor_session`, which only the platform's own
//! pages send. Neither ever holds a token.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path, Query, State};
use axum::http::header::{LOCATION, SET_COOKIE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{AppendHeaders, IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{PlatformError, cookie, internal, platform_error};
use crate::ids::ProjectId;
use crate::platform::Platform;
use crate::tenancy;

use super::super::application::{
    CallbackRefusal, Landing, Returned, StartRefusal, callback, providers, sign_out, start,
};
use super::super::domain::Cookie;
use super::super::ports::Binding;
use super::answers::{
    SESSION_COOKIE, SIGN_IN_COOKIE, console_body, ports, project_admin, set_cookie, start_refusal,
    started,
};

/// The longest issuer a request may name, as tenancy and `egress` bound one.
const ISSUER_MAX_CHARS: usize = protocol::ISSUER_MAX_CHARS;

/// The issuers a person may sign in to a project's console through.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Providers, examples(json!({"issuers": ["https://accounts.acme.example"]})))]
pub struct ProvidersBody {
    pub issuers: Vec<String>,
}

/// A sign-in to start at one of the project's providers, redeeming the invitation whose token is
/// given, or else opening a session for a project admin.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = SignInRequest, examples(
    json!({"issuer": "https://accounts.acme.example"}),
    json!({"issuer": "https://accounts.acme.example", "invitation": "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94"})
))]
pub struct SignInRequestBody {
    #[schema(min_length = 1, max_length = 255)]
    pub issuer: String,
    /// The token of the invitation's path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub invitation: Option<String>,
}

/// Where to send the browser to sign in; the answer also sets the sign-in cookie.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = SignIn, examples(json!({
    "authorization_url": "https://accounts.acme.example/authorize?response_type=code&client_id=xor-acme&state=x&code_challenge=y&code_challenge_method=S256&redirect_uri=https%3A%2F%2Fxor.acme.example%2Fv1%2Fsign-in%2Fcallback&scope=openid&nonce=z"
})))]
pub struct SignInBody {
    #[schema(format = "uri")]
    pub authorization_url: String,
}

/// The session's person, as their provider vouched for them and as the project knows them, the
/// project with the name its operator gave it, and when the session expires.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ConsoleSession, examples(json!({
    "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
    "project_name": "notes",
    "person_id": "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f",
    "issuer": "https://accounts.acme.example",
    "subject": "248289761001",
    "expires_at": "2026-12-18T23:00:00Z"
})))]
pub struct SessionBody {
    #[schema(format = "uuid")]
    pub project_id: String,
    /// The project's name, as the operator made it.
    pub project_name: String,
    /// The session's person in this project, as an act's or a credential's person names them.
    #[schema(format = "uuid")]
    pub person_id: String,
    pub issuer: String,
    pub subject: String,
    #[schema(format = "date-time")]
    pub expires_at: String,
}

/// A request body that asks for nothing more than the route says.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = Empty, examples(json!({})))]
pub struct EmptyBody {}

/// What the provider sends the browser back with.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct CallbackQuery {
    pub state: Option<String>,
    pub code: Option<String>,
}

/// The governance API's routes for the sign-in, sessions and admin acts.
pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(providers_handler))
        .routes(routes!(sign_in_handler))
        .routes(routes!(callback_handler))
        .routes(routes!(session_handler))
        .routes(routes!(sign_out_handler))
        .merge(super::acts::router())
        .merge(super::governed::router())
}

/// The issuers a person may sign in to the project's console through, without a session and
/// without anything else about them.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/providers",
    operation_id = "listProviders",
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The project's trusted issuers.", body = ProvidersBody),
        (status = 404, description = "No such project.", body = PlatformError),
    ),
)]
async fn providers_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
) -> Response {
    let none = || platform_error(StatusCode::NOT_FOUND, "no such project");
    let Ok(project) = ProjectId::parse(&project) else {
        return none();
    };
    match providers(&platform.tenancy, &project).await {
        Ok(issuers) if issuers.is_empty() => none(),
        Ok(issuers) => Json(ProvidersBody { issuers }).into_response(),
        Err(_) => internal(),
    }
}

/// Starts a sign-in at one of the project's providers, to redeem an invitation or to open a
/// session for a project admin; it sets the sign-in cookie, which the callback must find.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/sign-in",
    operation_id = "startSignIn",
    params(("project_id" = String, Path, format = "uuid")),
    request_body = SignInRequestBody,
    responses(
        (status = 200, description = "Started: send the browser to the provider.", body = SignInBody,
            headers(("Set-Cookie" = String, description = "`__Host-xor_sign_in`, for 10 minutes."))),
        (status = 400, description = "Not one such request.", body = PlatformError),
        (status = 403, description = "Not from the platform's own console.", body = PlatformError),
        (status = 404, description = "No such project, the project does not trust the issuer, or no such invitation waits.", body = PlatformError),
        (status = 409, description = "The provider's client secret is not stored, so no one signs in through it.", body = PlatformError),
        (status = 415, description = "The body is not JSON.", body = PlatformError),
        (status = 502, description = "The provider cannot be reached now.", body = PlatformError),
    ),
)]
async fn sign_in_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let asked: SignInRequestBody = match console_body(&platform, &headers, body) {
        Ok(asked) => asked,
        Err(refused) => return refused,
    };
    if !(1..=ISSUER_MAX_CHARS).contains(&asked.issuer.chars().count()) {
        return platform_error(StatusCode::BAD_REQUEST, "the issuer is not one");
    }
    let invitation_valid = asked.invitation.as_deref().is_none_or(protocol::is_uuid);
    let (Ok(project), true) = (ProjectId::parse(&project), invitation_valid) else {
        return start_refusal(&StartRefusal::Invitation);
    };
    let console = &platform.console;
    let invitation = asked.invitation.as_deref();
    match start(
        &ports(&platform),
        console,
        &project,
        &asked.issuer,
        invitation,
    )
    .await
    {
        Ok(begun) => {
            let body = Json(SignInBody {
                authorization_url: begun.authorization_url,
            });
            started(&begun.cookie, StatusCode::OK, body)
        }
        Err(refusal) => start_refusal(&refusal),
    }
}

/// A refusal's reason, which `console` shows and a governance client is told.
fn reason(refusal: &CallbackRefusal) -> &'static str {
    match refusal {
        CallbackRefusal::SignIn => "sign-in",
        CallbackRefusal::Provider | CallbackRefusal::Store(_) => "provider",
        CallbackRefusal::NotAdmin => "not-admin",
        CallbackRefusal::Limited => "limited",
        CallbackRefusal::Act(_) | CallbackRefusal::Session => "act",
    }
}

/// Where a governance client's sign-in sends the browser back: to its redirect address with the
/// one-time code and the client's `state`, or with `error=access_denied`, the reason and its
/// `state`.
fn client_location(client: &Binding, landing: &Result<Landing, CallbackRefusal>) -> Option<String> {
    match landing {
        Ok(Landing::Code(code)) => {
            let pairs = [("code", code.as_str()), ("state", client.state.as_str())];
            super::governed::back(&client.redirect_uri, &pairs)
        }
        Ok(_) => super::governed::denied(client, "sign-in"),
        Err(refusal) => super::governed::denied(client, reason(refusal)),
    }
}

/// Where the provider sends the browser back: the sign-in the browser's sign-in cookie holds is
/// completed, and the browser goes on to the project's console, with a session cookie when one
/// opened, or the reason it was refused; a governance client's sign-in goes back to the client.
#[utoipa::path(
    get,
    path = "/v1/sign-in/callback",
    operation_id = "completeSignIn",
    params(CallbackQuery),
    responses(
        (status = 303, description = "Completed or refused: to `/console/{project}/`, with `?act=<id>` once an act's sign-in counted, or `?refused=<reason>`; for a governance client's sign-in, to its redirect address with `code` and its `state`, or with `error=access_denied`, `reason` and its `state`. A reason is `sign-in`, `provider`, `not-admin`, `limited` or `act`.",
            headers(
                ("Location" = String, description = "The project's console, or the governance client's redirect address."),
                ("Set-Cookie" = String, description = "`__Host-xor_sign_in` removed, and `__Host-xor_session` once a session opened."),
            )),
        (status = 400, description = "No sign-in cookie of this platform.", body = PlatformError),
    ),
)]
async fn callback_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Query(returned): Query<CallbackQuery>,
) -> Response {
    let Some(held) = cookie(&headers, SIGN_IN_COOKIE).and_then(Cookie::parse) else {
        return platform_error(
            StatusCode::BAD_REQUEST,
            "no sign-in of this browser is under way; start it from the project's console",
        );
    };
    let page = format!("/console/{}/", held.project);
    let mut cookies = vec![set_cookie(SIGN_IN_COOKIE, "", 0, "Lax")];
    let back = Returned {
        state: returned.state.as_deref().unwrap_or_default(),
        code: returned.code.as_deref(),
    };
    let completed = callback(&ports(&platform), &platform.console, &held, &back).await;
    let location = if let Some(client) = &completed.client {
        match client_location(client, &completed.landing) {
            Some(location) => location,
            None => return internal(),
        }
    } else {
        console_location(&platform, page, &mut cookies, completed.landing)
    };
    let headers = cookies.into_iter().map(|value| (SET_COOKIE, value));
    (
        StatusCode::SEE_OTHER,
        AppendHeaders(headers),
        [(LOCATION, location)],
    )
        .into_response()
}

/// Where a console's sign-in sends the browser back: its project's console page, with the session
/// cookie when one opened.
fn console_location(
    platform: &Platform,
    page: String,
    cookies: &mut Vec<String>,
    landing: Result<Landing, CallbackRefusal>,
) -> String {
    match landing {
        Ok(Landing::Session(session)) => {
            let lifetime = platform.console.lifetime.seconds();
            cookies.push(set_cookie(
                SESSION_COOKIE,
                &session.value(),
                lifetime,
                "Strict",
            ));
            page
        }
        Ok(Landing::Act(act)) => format!("{page}?act={act}"),
        // A console's sign-in never ends with a client's code.
        Ok(Landing::Code(_)) => page,
        Err(refusal) => format!("{page}?refused={}", reason(&refusal)),
    }
}

/// The session's person and project.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/session",
    operation_id = "readSession",
    security(("session" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The session's person.", body = SessionBody),
        (status = 401, description = "No session of this project.", body = PlatformError),
        (status = 403, description = "The session's person is not a project admin of the project.", body = PlatformError),
    ),
)]
async fn session_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    headers: HeaderMap,
) -> Response {
    let admin = match project_admin(&platform, &headers, &project).await {
        Ok(admin) => admin,
        Err(refused) => return refused,
    };
    let Ok(Some(project_name)) = tenancy::project_name(&platform.tenancy, &admin.project).await
    else {
        return internal();
    };
    let person = admin.person;
    Json(SessionBody {
        project_id: admin.project.to_string(),
        project_name,
        person_id: person.id.to_string(),
        issuer: person.issuer,
        subject: person.subject,
        expires_at: admin.expires_at,
    })
    .into_response()
}

/// Ends the session: its cookie, kept or copied, opens nothing afterwards.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/sign-out",
    operation_id = "signOut",
    security(("session" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    request_body = EmptyBody,
    responses(
        (status = 204, description = "Signed out.",
            headers(("Set-Cookie" = String, description = "`__Host-xor_session` removed."))),
        (status = 400, description = "Not one such request.", body = PlatformError),
        (status = 401, description = "No session of this project.", body = PlatformError),
        (status = 403, description = "Not from the platform's own console, or not a project admin.", body = PlatformError),
        (status = 415, description = "The body is not JSON.", body = PlatformError),
    ),
)]
async fn sign_out_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if let Err(refused) = console_body::<EmptyBody>(&platform, &headers, body) {
        return refused;
    }
    let admin = match project_admin(&platform, &headers, &project).await {
        Ok(admin) => admin,
        Err(refused) => return refused,
    };
    match sign_out(&platform.identity, &admin).await {
        Ok(()) => (
            StatusCode::NO_CONTENT,
            AppendHeaders([(SET_COOKIE, set_cookie(SESSION_COOKIE, "", 0, "Strict"))]),
        )
            .into_response(),
        Err(_) => internal(),
    }
}
