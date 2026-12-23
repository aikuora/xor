//! The platform API's routes for `console` about Grants and revocations: the project's Grants,
//! revoking one, and where a revocation stands, a Grant's or a credential's. Each checks the
//! session and the project-admin role again, and revoking, which changes something, comes from the
//! platform's own console with a JSON body.

use std::collections::BTreeMap;

use axum::{
    Json,
    body::Bytes,
    extract::{Path, State, rejection::BytesRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::credentials;
use crate::http::{
    PlatformError, RevocationBody, internal, no_revocation, platform_error, revocation_answer,
};
use crate::identity::{EmptyBody, Governor, governed};
use crate::ids::{CredentialId, GrantId};
use crate::platform::Platform;

use super::super::application::{GrantView, RevokeRefusal, grants, revocation, revoke};

/// One Grant not revoked: what its tool may call, with the values a project admin approved, and
/// whether it applies to the project's newest version.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Grant, examples(json!({
    "id": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d",
    "tool": "add_note",
    "connector": "notes",
    "endpoint": "create",
    "method": "POST",
    "path": "/notes",
    "effect": "write",
    "host": "api.notes.example",
    "credential": "bearer",
    "facts": {"text": "body"},
    "applies": true
})))]
pub struct GrantBody {
    #[schema(format = "uuid")]
    pub id: String,
    pub tool: String,
    pub connector: String,
    pub endpoint: String,
    pub method: String,
    pub path: String,
    pub effect: String,
    /// The connector's host it was approved with; `null` for a Grant kept without values.
    #[schema(required = true)]
    pub host: Option<String>,
    #[schema(required = true)]
    pub credential: Option<String>,
    /// Each fact by its name, and where it travels.
    pub facts: BTreeMap<String, String>,
    /// Whether the newest version declares exactly what was approved, so its calls may be made.
    pub applies: bool,
}

/// The project's Grants not revoked.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Grants, examples(json!({"grants": []})))]
pub struct GrantsBody {
    pub grants: Vec<GrantBody>,
}

impl From<GrantView> for GrantBody {
    fn from(view: GrantView) -> Self {
        let endpoint = view.kept.grant.endpoint;
        let values = view.kept.values;
        Self {
            id: view.kept.id.to_string(),
            tool: view.kept.tool.as_str().to_owned(),
            connector: endpoint.connector,
            endpoint: endpoint.name,
            method: endpoint.method.as_str().to_owned(),
            path: endpoint.path,
            effect: view.kept.grant.effect.as_str().to_owned(),
            host: values.as_ref().map(|values| values.host.clone()),
            credential: values.as_ref().map(|values| values.credential.clone()),
            facts: values.map_or_default(|values| values.facts),
            applies: view.applies,
        }
    }
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(grants_handler))
        .routes(routes!(revoke_handler))
        .routes(routes!(revocation_handler))
}

fn no_grant() -> Response {
    platform_error(StatusCode::NOT_FOUND, RevokeRefusal::NotFound.to_string())
}

/// The project's Grants, each with whether it applies now.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/grants",
    operation_id = "listGrants",
    security(("governance" = []), ("session" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The Grants not revoked.", body = GrantsBody),
        (status = 401, description = "No governance token or session of this project.", body = PlatformError),
        (status = 403, description = "The session's person is not a project admin of the project.", body = PlatformError),
    ),
)]
async fn grants_handler(State(platform): State<Platform>, Governor(admin): Governor) -> Response {
    match grants(&platform.governance, &platform.deploys, &admin.project).await {
        Ok(views) => Json(GrantsBody {
            grants: views.into_iter().map(GrantBody::from).collect(),
        })
        .into_response(),
        Err(_) => internal(),
    }
}

/// Revokes a Grant: from now on no call it allowed is recorded or sent, and the runs waiting or
/// queued on it fail. It needs no new sign-in.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/grants/{grant_id}/revoke",
    operation_id = "revokeGrant",
    security(("governance" = []), ("session" = [])),
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("grant_id" = String, Path, format = "uuid"),
    ),
    request_body = EmptyBody,
    responses(
        (status = 200, description = "Revoked; the revocation, pending until confirmed.", body = RevocationBody),
        (status = 400, description = "Not one such request.", body = PlatformError),
        (status = 401, description = "No governance token or session of this project.", body = PlatformError),
        (status = 403, description = "Not from the platform's own console, or not a project admin.", body = PlatformError),
        (status = 404, description = "No such Grant, or it was already revoked.", body = PlatformError),
        (status = 415, description = "The body is not JSON.", body = PlatformError),
    ),
)]
async fn revoke_handler(
    State(platform): State<Platform>,
    Path((project, grant)): Path<(String, String)>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let admin = match governed::<EmptyBody>(&platform, &headers, &project, body).await {
        Ok((admin, _)) => admin,
        Err(refused) => return refused,
    };
    let Ok(grant) = GrantId::parse(&grant) else {
        return no_grant();
    };
    let acting = (&admin.project, admin.person());
    match revoke(&platform.governance, &platform, &platform, acting, &grant).await {
        Ok(revoked) => Json(RevocationBody::new(&revoked, false)).into_response(),
        Err(RevokeRefusal::NotFound) => no_grant(),
        Err(RevokeRefusal::Store(_)) => internal(),
    }
}

/// Where a revocation stands, a Grant's or a connector's credential's, by its id, which is the id of
/// what it revoked: `pending` until `vault` deleted a credential and every call recorded through
/// what was revoked ended or was marked uncertain, then `confirmed`.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/revocations/{revocation_id}",
    operation_id = "readRevocation",
    security(("governance" = []), ("session" = [])),
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("revocation_id" = String, Path, format = "uuid"),
    ),
    responses(
        (status = 200, description = "The revocation.", body = RevocationBody),
        (status = 401, description = "No governance token or session of this project.", body = PlatformError),
        (status = 403, description = "The session's person is not a project admin of the project.", body = PlatformError),
        (status = 404, description = "No such revocation.", body = PlatformError),
    ),
)]
async fn revocation_handler(
    State(platform): State<Platform>,
    Governor(admin): Governor,
    Path((_, revoked)): Path<(String, String)>,
) -> Response {
    let (Ok(grant), Ok(credential)) = (GrantId::parse(&revoked), CredentialId::parse(&revoked))
    else {
        return no_revocation();
    };
    let project = &admin.project;
    let found = match revocation(&platform.governance, &platform, project, &grant).await {
        Ok(None) => {
            let ports = (&platform.credentials, &platform.vault, &platform);
            credentials::revocation(ports, project, &credential).await
        }
        found => found,
    };
    revocation_answer(&found, &grant.into())
}

#[cfg(test)]
mod tests {
    use crate::http::RevocationBody;
    use crate::http::contract::round_trips;

    use super::{GrantBody, GrantsBody};

    #[test]
    fn its_bodies_match_the_governance_contract() {
        round_trips::<GrantBody>("external/governance.openapi.json", "Grant");
        round_trips::<GrantsBody>("external/governance.openapi.json", "Grants");
        round_trips::<RevocationBody>("external/governance.openapi.json", "Revocation");
    }
}
