//! The platform API's routes for admin acts: one is asked for first and answered with the sign-in
//! to make for it, then performed once by the same session.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State, rejection::BytesRejection};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::http::{PlatformError, internal, platform_error};
use crate::ids::ActId;
use crate::platform::Platform;

use super::super::application::{Admin, PerformRefusal, ask, perform};
use super::super::domain::{ActKind, ActRefusal};
use super::answers::{console_body, ports, project_admin, start_refusal, started};
use super::http::EmptyBody;

fn kinds() -> utoipa::openapi::schema::Object {
    protocol::one_of(&ActKind::ALL.map(ActKind::as_str))
}

fn performed() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["performed"])
}

/// An act to ask for. Any other field, an issuer among them, is ignored: its sign-in is always made
/// at the issuer the session's person signed in through.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ActRequest, examples(json!({"kind": "enter_credential"})))]
pub struct ActRequestBody {
    #[schema(schema_with = kinds)]
    pub kind: String,
}

/// An act just asked for, with the sign-in to make for it; entering a credential carries the
/// ticket the sealed credential must name. The answer also sets the sign-in cookie.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Act, examples(
    json!({
        "id": "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40",
        "kind": "enter_credential",
        "ticket": "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b",
        "authorization_url": "https://accounts.acme.example/authorize?response_type=code&prompt=login&max_age=0"
    }),
    json!({
        "id": "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40",
        "kind": "revoke_credential",
        "ticket": null,
        "authorization_url": "https://accounts.acme.example/authorize?response_type=code&prompt=login&max_age=0"
    })
))]
pub struct ActBody {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(schema_with = kinds)]
    pub kind: String,
    #[schema(required = true, format = "uuid")]
    pub ticket: Option<String>,
    #[schema(format = "uri")]
    pub authorization_url: String,
}

/// An act, once performed.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = PerformedAct, examples(json!({
    "id": "3f6b2d1e-8c4a-4e7f-9b2d-1c5e8a7f6d40",
    "kind": "revoke_credential",
    "state": "performed"
})))]
pub struct PerformedBody {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(schema_with = kinds)]
    pub kind: String,
    #[schema(schema_with = performed)]
    pub state: String,
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(ask_handler))
        .routes(routes!(perform_handler))
}

/// The project admin of a request of the project's console that changes something, once it came
/// from the platform's own console with a body of `T`.
async fn console_admin<T: serde::de::DeserializeOwned>(
    platform: &Platform,
    headers: &HeaderMap,
    project: &str,
    body: Result<Bytes, BytesRejection>,
) -> Result<(Admin, T), Response> {
    let asked = console_body(platform, headers, body)?;
    let admin = project_admin(platform, headers, project).await?;
    Ok((admin, asked))
}

/// Asks for an act, answered with the sign-in to make for it at the session person's provider,
/// which asks them to authenticate again now.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/acts",
    operation_id = "askAct",
    security(("session" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    request_body = ActRequestBody,
    responses(
        (status = 201, description = "Asked: sign in again for it.", body = ActBody,
            headers(("Set-Cookie" = String, description = "`__Host-xor_sign_in`, for 10 minutes."))),
        (status = 400, description = "Not one such request.", body = PlatformError),
        (status = 401, description = "No session of this project's console.", body = PlatformError),
        (status = 403, description = "Not from the platform's own console, or the session's person is not a project admin.", body = PlatformError),
        (status = 415, description = "The body is not JSON.", body = PlatformError),
        (status = 502, description = "The session person's provider cannot be reached now.", body = PlatformError),
    ),
)]
async fn ask_handler(
    State(platform): State<Platform>,
    Path(project): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let (admin, asked) =
        match console_admin::<ActRequestBody>(&platform, &headers, &project, body).await {
            Ok(found) => found,
            Err(refused) => return refused,
        };
    let Some(kind) = ActKind::parse(&asked.kind) else {
        return platform_error(StatusCode::BAD_REQUEST, "no such kind of act");
    };
    match ask(&ports(&platform), &platform.console, &admin, kind).await {
        Ok((act, begun)) => {
            let body = Json(ActBody {
                id: act.id.to_string(),
                kind: act.kind.as_str().to_owned(),
                ticket: act.ticket,
                authorization_url: begun.authorization_url,
            });
            started(&begun.cookie, StatusCode::CREATED, body)
        }
        Err(refusal) => start_refusal(&refusal),
    }
}

/// Performs an act of this session, once, within 5 minutes of the sign-in made for it.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/acts/{act_id}/perform",
    operation_id = "performAct",
    security(("session" = [])),
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("act_id" = String, Path, format = "uuid"),
    ),
    request_body = EmptyBody,
    responses(
        (status = 200, description = "Performed.", body = PerformedBody),
        (status = 400, description = "Not one such request.", body = PlatformError),
        (status = 401, description = "No session of this project.", body = PlatformError),
        (status = 403, description = "Not from the platform's own console, not a project admin, or without a sign-in made for the act after it was asked for in the last 5 minutes.", body = PlatformError),
        (status = 404, description = "No such act of this session.", body = PlatformError),
        (status = 409, description = "The act was already performed.", body = PlatformError),
        (status = 415, description = "The body is not JSON.", body = PlatformError),
    ),
)]
async fn perform_handler(
    State(platform): State<Platform>,
    Path((project, act)): Path<(String, String)>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let admin = match console_admin::<EmptyBody>(&platform, &headers, &project, body).await {
        Ok((admin, _)) => admin,
        Err(refused) => return refused,
    };
    let Ok(act) = ActId::parse(&act) else {
        return platform_error(StatusCode::NOT_FOUND, PerformRefusal::NotFound.to_string());
    };
    match perform(&platform.identity, &admin, &act).await {
        Ok(kind) => Json(PerformedBody {
            id: act.to_string(),
            kind: kind.as_str().to_owned(),
            state: "performed".to_owned(),
        })
        .into_response(),
        Err(refusal) => {
            let status = match &refusal {
                PerformRefusal::NotFound => StatusCode::NOT_FOUND,
                PerformRefusal::Refused(ActRefusal::Performed) => StatusCode::CONFLICT,
                PerformRefusal::Refused(_) => StatusCode::FORBIDDEN,
                PerformRefusal::Store(_) => return internal(),
            };
            platform_error(status, refusal.to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::super::http::{
        EmptyBody, ProvidersBody, SessionBody, SignInBody, SignInRequestBody,
    };
    use super::{ActBody, ActRequestBody, PerformedBody};

    const PLATFORM: &str = "external/platform.openapi.json";

    #[test]
    fn its_bodies_match_the_platform_contract() {
        round_trips::<ProvidersBody>(PLATFORM, "Providers");
        round_trips::<SignInRequestBody>(PLATFORM, "SignInRequest");
        round_trips::<SignInBody>(PLATFORM, "SignIn");
        round_trips::<SessionBody>(PLATFORM, "ConsoleSession");
        round_trips::<EmptyBody>(PLATFORM, "Empty");
        round_trips::<ActRequestBody>(PLATFORM, "ActRequest");
        round_trips::<ActBody>(PLATFORM, "Act");
        round_trips::<PerformedBody>(PLATFORM, "PerformedAct");
    }
}
