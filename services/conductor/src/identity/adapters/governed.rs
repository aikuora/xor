//! The governance API's routes of a governance client the installer registered: the sign-in it
//! sends a person to make (OAuth 2.0's authorization request, RFC 6749 section 4.1, with PKCE, RFC
//! 7636), the trade of the one-time code it gets back for a governance token (RFC 9068), the
//! token's person, and its sign-out.

use axum::extract::rejection::{BytesRejection, FormRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::header::{CACHE_CONTROL, LOCATION};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{AppendHeaders, IntoResponse, Response};
use axum::{Form, Json, body::Bytes};
use link::Url;
use serde::Deserialize;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{PlatformError, internal, json_body, json_typed, platform_error};
use crate::ids::{ActId, ProjectId};
use crate::platform::Platform;
use crate::tenancy;

use super::super::application::{
    Authorize, StartRefusal, Through, TokenRefusal, authorize, sign_out_governance, trade,
};
use super::super::domain::{is_challenge, is_state};
use super::super::ports::Binding;
use super::answers::{ports, started, token_admin};
use super::clients::requested;
use super::governed_bodies::{
    CodeTradeBody, GovernanceSignOutBody, GovernanceTokenBody, GovernorBody, GrantErrorBody,
};

/// The longest issuer or login hint a request may name, as tenancy and `egress` bound one.
const NAME_MAX_CHARS: usize = protocol::ISSUER_MAX_CHARS;
/// No answer of the trade is kept by any cache (RFC 6749, section 5.1).
const NO_STORE: (axum::http::HeaderName, &str) = (CACHE_CONTROL, "no-store");

/// A governance client's sign-in, as its authorization request asks for it.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct AuthorizeQuery {
    /// The client, as the installer registered it.
    #[param(required = true)]
    pub client_id: Option<String>,
    /// One of the client's redirect addresses; one on the loopback matches on any port.
    #[param(required = true, format = "uri")]
    pub redirect_uri: Option<String>,
    /// Sent back to the redirect address as it came.
    #[param(required = true, min_length = 1, max_length = 256)]
    pub state: Option<String>,
    /// The SHA-256 of the client's verifier, in unpadded base64url.
    #[param(required = true, min_length = 43, max_length = 43)]
    pub code_challenge: Option<String>,
    #[param(required = true, inline)]
    pub code_challenge_method: Option<ChallengeMethod>,
    /// The provider to sign in at; the project's only one when not named. An act's sign-in is
    /// made at its person's own, whatever this says.
    #[param(min_length = 1, max_length = 255)]
    pub issuer: Option<String>,
    /// Whom the provider should sign in, passed to it as it came.
    #[param(min_length = 1, max_length = 255)]
    pub login_hint: Option<String>,
    /// The token of an invitation the sign-in redeems.
    #[param(format = "uuid")]
    pub invitation: Option<String>,
    /// The act, asked with a governance token of this client, the sign-in is made for.
    #[param(format = "uuid")]
    pub act: Option<String>,
}

/// The one PKCE method a client may use (RFC 7636, section 4.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ToSchema)]
pub enum ChallengeMethod {
    S256,
}

/// The governance API's routes of governance clients.
pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(authorize_handler))
        .routes(routes!(trade_handler))
        .routes(routes!(governor_handler))
        .routes(routes!(governance_sign_out_handler))
}

/// `address` with `pairs` added to its query, as a client's redirect address is answered.
pub fn back(address: &str, pairs: &[(&str, &str)]) -> Option<String> {
    let mut url = Url::parse(address).ok()?;
    url.query_pairs_mut().extend_pairs(pairs);
    Some(url.into())
}

/// The answer sending the browser back to a client's redirect address, refused for `reason`.
pub fn denied(binding: &Binding, reason: &str) -> Option<String> {
    let pairs = [
        ("error", "access_denied"),
        ("reason", reason),
        ("state", binding.state.as_str()),
    ];
    back(&binding.redirect_uri, &pairs)
}

/// What a governance client's request is bound to, once the client is registered with that
/// redirect address.
fn binding(platform: &Platform, query: &AuthorizeQuery) -> Option<Binding> {
    let client = platform
        .governing
        .clients
        .client(query.client_id.as_deref()?)?;
    let redirect = query.redirect_uri.as_deref()?;
    if !client.redirects_to(&requested(redirect)?) {
        return None;
    }
    let state = query.state.as_deref().filter(|state| is_state(state))?;
    let challenge = query
        .code_challenge
        .as_deref()
        .filter(|text| is_challenge(text))?;
    query.code_challenge_method?;
    Some(Binding {
        client_id: client.id.clone(),
        redirect_uri: redirect.to_owned(),
        state: state.to_owned(),
        challenge: challenge.to_owned(),
    })
}

/// The sign-in a client's request asks for, once it is one: an act's, or one that may redeem an
/// invitation, never both, each named as an id.
fn authorization(binding: Binding, query: &AuthorizeQuery) -> Option<Authorize<'_>> {
    let named = |text: &Option<String>| {
        text.as_deref()
            .is_none_or(|text| (1..=NAME_MAX_CHARS).contains(&text.chars().count()))
    };
    if !(named(&query.issuer) && named(&query.login_hint)) {
        return None;
    }
    let act = query.act.as_deref().map(ActId::parse).transpose().ok()?;
    let invitation = query.invitation.as_deref();
    if invitation.is_some_and(|token| !protocol::is_uuid(token))
        || act.is_some() && invitation.is_some()
    {
        return None;
    }
    Some(Authorize {
        binding,
        issuer: query.issuer.as_deref(),
        login_hint: query.login_hint.as_deref(),
        invitation,
        act,
    })
}

/// A sign-in refusal's reason, as a client's redirect address is told it.
fn start_reason(refusal: &StartRefusal) -> &'static str {
    match refusal {
        StartRefusal::Invitation => "sign-in",
        StartRefusal::Act => "act",
        _ => "provider",
    }
}

/// Starts the sign-in a registered governance client asks for: the browser goes to the provider
/// with the sign-in cookie set, and the callback sends it back to the client's redirect address
/// with a one-time code and the client's `state`. With `act`, the act's person signs in again now,
/// at their own provider. An unknown client, or a redirect address it did not register, is
/// refused here and the browser is sent nowhere.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/authorize",
    operation_id = "authorize",
    params(("project_id" = String, Path, format = "uuid"), AuthorizeQuery),
    responses(
        (status = 303, description = "To the provider, with the sign-in cookie set; or, when the sign-in cannot start, back to the redirect address with `error=access_denied`, a `reason` (`sign-in` for no such invitation, `act` for no act of this client waiting, `provider` otherwise) and the client's `state`.",
            headers(
                ("Location" = String, description = "The provider's authorization endpoint, or the client's redirect address."),
                ("Set-Cookie" = String, description = "`__Host-xor_sign_in`, for 10 minutes, when the sign-in started."),
            )),
        (status = 400, description = "No such client, a redirect address it did not register, or not one such request.", body = PlatformError),
    ),
)]
async fn authorize_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    query: Result<Query<AuthorizeQuery>, QueryRejection>,
) -> Response {
    let refused = || {
        platform_error(
            StatusCode::BAD_REQUEST,
            "no such governance client, not one of its redirect addresses, or not one such request",
        )
    };
    let Ok(Query(query)) = query else {
        return refused();
    };
    let (Ok(project), Some(binding)) = (ProjectId::parse(&project), binding(&platform, &query))
    else {
        return refused();
    };
    let Some(asked) = authorization(binding, &query) else {
        return refused();
    };
    match authorize(&ports(&platform), &platform.console, &project, &asked).await {
        Ok(begun) => started(
            &begun.cookie,
            StatusCode::SEE_OTHER,
            [(LOCATION, begun.authorization_url)],
        ),
        Err(refusal) => match denied(&asked.binding, start_reason(&refusal)) {
            Some(location) => (StatusCode::SEE_OTHER, [(LOCATION, location)]).into_response(),
            None => internal(),
        },
    }
}

/// A trade refused, never saying why.
fn grant_refused() -> Response {
    let body = Json(GrantErrorBody {
        error: "invalid_grant".to_owned(),
    });
    (StatusCode::BAD_REQUEST, AppendHeaders([NO_STORE]), body).into_response()
}

/// Trades a sign-in's one-time code for a governance token of its person in the project, once,
/// within 60 seconds, with the redirect address and client it was sent to and the verifier of the
/// sign-in's challenge. It takes no credential of a browser or an app: the code and its verifier
/// are the proof. An act's code is never traded; its act is performed with it.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/governance/token",
    operation_id = "tradeCode",
    params(("project_id" = String, Path, format = "uuid")),
    request_body(content = CodeTradeBody, content_type = "application/x-www-form-urlencoded"),
    responses(
        (status = 200, description = "A governance token of the person; no cache keeps it.", body = GovernanceTokenBody),
        (status = 400, description = "Not the trade's form, or a code that trades for nothing: unknown, spent, expired, sent to another client or address, an act's, without its verifier, or of someone no longer a project admin.", body = GrantErrorBody),
    ),
)]
async fn trade_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    form: Result<Form<Vec<(String, String)>>, FormRejection>,
) -> Response {
    let fields = form.map_or_else(|_| Vec::new(), |Form(fields)| fields);
    let Ok(project) = ProjectId::parse(&project) else {
        return grant_refused();
    };
    let ports = (
        &platform.identity,
        &platform.signing.keys,
        &platform.tenancy,
    );
    let origin = platform.console.address.origin();
    match trade(ports, (origin, &platform.governing), &project, &fields).await {
        Ok(issued) => (
            AppendHeaders([NO_STORE]),
            Json(GovernanceTokenBody {
                access_token: issued.token,
                token_type: "Bearer".to_owned(),
                expires_in: issued.expires_in,
            }),
        )
            .into_response(),
        Err(TokenRefusal::Invalid) => grant_refused(),
        Err(TokenRefusal::Unsigned | TokenRefusal::Store(_)) => internal(),
    }
}

/// The governance token's person and project, and the client it was issued to.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/governance",
    operation_id = "readGovernor",
    security(("governance" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The token's person.", body = GovernorBody),
        (status = 401, description = "No governance token of this project that counts.", body = PlatformError),
        (status = 403, description = "The token's person is no longer a project admin of the project.", body = PlatformError),
    ),
)]
async fn governor_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    headers: HeaderMap,
) -> Response {
    let admin = match token_admin(&platform, &headers, &project).await {
        Ok(admin) => admin,
        Err(refused) => return refused,
    };
    let Through::Token { client_id, .. } = admin.through else {
        return internal();
    };
    let Ok(Some(project_name)) = tenancy::project_name(&platform.tenancy, &admin.project).await
    else {
        return internal();
    };
    Json(GovernorBody {
        project_id: admin.project.to_string(),
        project_name,
        person_id: admin.person.id.to_string(),
        issuer: admin.person.issuer,
        subject: admin.person.subject,
        client_id,
        expires_at: admin.expires_at,
    })
    .into_response()
}

/// Ends the governance token it comes with or, with `all`, every governance token of its person in
/// the project, through any client: none of them governs afterwards. Platform tokens and console
/// sessions stay.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/governance/sign-out",
    operation_id = "signOutGovernance",
    security(("governance" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    request_body = GovernanceSignOutBody,
    responses(
        (status = 204, description = "Signed out."),
        (status = 400, description = "Not one such request.", body = PlatformError),
        (status = 401, description = "No governance token of this project that counts.", body = PlatformError),
        (status = 403, description = "The token's person is no longer a project admin of the project.", body = PlatformError),
        (status = 415, description = "The body is not JSON.", body = PlatformError),
    ),
)]
async fn governance_sign_out_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path(project): Path<String>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let asked = json_typed(&headers).and_then(|()| json_body::<GovernanceSignOutBody>(body));
    let asked = match asked {
        Ok(asked) => asked,
        Err(refused) => return refused,
    };
    let admin = match token_admin(&platform, &headers, &project).await {
        Ok(admin) => admin,
        Err(refused) => return refused,
    };
    let all = asked.all.unwrap_or(false);
    match sign_out_governance(&platform.identity, &admin, all).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => internal(),
    }
}
