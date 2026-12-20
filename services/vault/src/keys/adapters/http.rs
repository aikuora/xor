//! The route `conductor` reads a project's public key from, to hand to whoever seals.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::{Error, ProjectKey};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::callers::Caller;
use crate::http::{admit, error, internal};
use crate::ids::ProjectId;
use crate::vault::Vault;

pub fn router() -> OpenApiRouter<Vault> {
    OpenApiRouter::new().routes(routes!(key_handler))
}

/// Gives the project's public key and its id, making the key pair on the project's first ask.
#[utoipa::path(
    get,
    path = "/v1/projects/{project}/key",
    operation_id = "readProjectKey",
    security(("conductor" = [])),
    params(("project" = String, Path, format = "uuid", description = "The project.")),
    responses(
        (status = 200, description = "The project's public key and its id.", body = ProjectKey),
        (status = 400, description = "The project is not a UUID.", body = Error),
        (status = 401, description = "No known service key.", body = Error),
        (status = 403, description = "The service key is not conductor's.", body = Error),
        (status = 500, description = "The key service or the database failed.", body = Error),
    ),
)]
async fn key_handler(
    State(vault): State<Vault>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Response {
    if let Err(refused) = admit(&vault, &headers, Caller::Conductor).await {
        return refused;
    }
    let Some(project) = ProjectId::parse(&project) else {
        return error(StatusCode::BAD_REQUEST, "the project is not a UUID");
    };
    match vault.keys.project_key(&project).await {
        Ok(key) => Json(ProjectKey {
            key: key.id.as_str().to_owned(),
            public_key: URL_SAFE_NO_PAD.encode(key.public.as_bytes()),
        })
        .into_response(),
        Err(_) => internal(),
    }
}
