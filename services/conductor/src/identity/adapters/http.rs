//! The governance API's routes of every sign-in: a project's issuers and the provider's callback.
//! The browser holds one cookie, `__Host-xor_sign_in`, `<project id>.<random value>`, only while a
//! sign-in is under way; it travels on the provider's cross-site return, and never holds a token.

use axum::Json;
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

use super::super::application::{CallbackRefusal, Completed, Returned, callback, providers};
use super::super::domain::Cookie;
use super::answers::{SIGN_IN_COOKIE, ports, set_cookie};

/// The issuers a project admin signs in to a project through.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Providers, examples(json!({"issuers": ["https://accounts.acme.example"]})))]
pub struct ProvidersBody {
    pub issuers: Vec<String>,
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

/// The governance API's routes for the sign-in, governance clients and admin acts.
pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(providers_handler))
        .routes(routes!(callback_handler))
        .merge(super::acts::router())
        .merge(super::governed::router())
}

/// The issuers a project admin signs in to the project through, without a credential and without
/// anything else about them.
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

/// A refusal's reason, which a governance client is told.
fn reason(refusal: &CallbackRefusal) -> &'static str {
    match refusal {
        CallbackRefusal::SignIn => "sign-in",
        CallbackRefusal::Provider | CallbackRefusal::Store(_) => "provider",
        CallbackRefusal::NotAdmin => "not-admin",
        CallbackRefusal::Limited => "limited",
        CallbackRefusal::Act(_) | CallbackRefusal::Asker => "act",
    }
}

/// Where a governance client's sign-in sends the browser back: to its redirect address with the
/// one-time code and the client's `state`, or with `error=access_denied`, the reason and its
/// `state`.
fn client_location(completed: &Completed) -> Option<String> {
    let client = &completed.client;
    match &completed.code {
        Ok(code) => {
            let pairs = [("code", code.as_str()), ("state", client.state.as_str())];
            super::governed::back(&client.redirect_uri, &pairs)
        }
        Err(refusal) => super::governed::denied(client, reason(refusal)),
    }
}

/// Where the provider sends the browser back: the sign-in the browser's sign-in cookie holds is
/// completed, and the browser goes back to the governance client that started it, with the
/// one-time code or the reason it was refused. A browser whose cookie holds no sign-in waiting for
/// that state is sent nowhere, since no client is known to send it to.
#[utoipa::path(
    get,
    path = "/v1/sign-in/callback",
    operation_id = "completeSignIn",
    params(CallbackQuery),
    responses(
        (status = 303, description = "Completed or refused: to the governance client's redirect address with `code` and its `state`, or with `error=access_denied`, `reason` and its `state`. A reason is `provider`, `not-admin`, `limited` or `act`.",
            headers(
                ("Location" = String, description = "The governance client's redirect address."),
                ("Set-Cookie" = String, description = "`__Host-xor_sign_in` removed."),
            )),
        (status = 400, description = "No sign-in cookie of this platform, or no sign-in of this browser waits for that state: it expired, was used, or another site started it.", body = PlatformError,
            headers(("Set-Cookie" = String, description = "`__Host-xor_sign_in` removed, when the request carried it."))),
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
            "no sign-in of this browser is under way; start it from a governance client",
        );
    };
    let removed = AppendHeaders([(SET_COOKIE, set_cookie(SIGN_IN_COOKIE, "", 0, "Lax"))]);
    let back = Returned {
        state: returned.state.as_deref().unwrap_or_default(),
        code: returned.code.as_deref(),
    };
    let completed = match callback(&ports(&platform), &platform.address, &held, &back).await {
        Ok(completed) => completed,
        Err(CallbackRefusal::Store(_)) => return internal(),
        Err(refusal) => {
            let refused = platform_error(StatusCode::BAD_REQUEST, refusal.to_string());
            return (removed, refused).into_response();
        }
    };
    match client_location(&completed) {
        Some(location) => (StatusCode::SEE_OTHER, removed, [(LOCATION, location)]).into_response(),
        None => internal(),
    }
}
