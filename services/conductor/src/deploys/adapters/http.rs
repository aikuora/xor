//! The deploy API: a builder, with a deploy credential of the project, uploads a version's bundle
//! and reads how its build went and what waits for a project admin.

use axum::{
    Json,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use protocol::one_of;
use serde::{Deserialize, Serialize};
use utoipa::{ToSchema, openapi::schema::Object};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::http::{PlatformError, bearer, internal, platform_error};
use crate::ids::ProjectId;
use crate::platform::Platform;

use super::super::application::{DeployError, VersionView, read_version, upload};
use super::super::domain::{BUNDLE_MAX_BYTES, KeyState, ModelProvider, ProviderKind, VersionState};
use super::wire::ChangeBody;

/// The largest upload read: room for a bundle of the largest size, escaped as JSON text.
const UPLOAD_LIMIT_BYTES: usize = BUNDLE_MAX_BYTES * 2 + 4096;

pub(super) fn version_states() -> Object {
    one_of(&VersionState::ALL.map(VersionState::as_str))
}

fn key_states() -> Object {
    one_of(&[KeyState::Entered, KeyState::Needed].map(KeyState::as_str))
}

/// A version's bundle: one ES module with every dependency inlined, as the SDK's build writes it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = NewVersion, examples(json!({"bundle": "export function manifest() { return \"{}\"; }"})))]
pub struct NewVersionBody {
    #[schema(min_length = 1, max_length = 8_388_608)]
    pub bundle: String,
}

/// The version just added, which starts building.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = VersionAccepted, examples(json!({"version": 1})))]
pub struct AcceptedBody {
    #[schema(minimum = 1)]
    pub version: u32,
}

/// A version: whether it builds, runs or was refused and why, the changes it makes that wait for a
/// project admin, how many project admins the project has, its invited first one included, and
/// each model provider it declares, with whether its key is entered for that name and kind.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Version, examples(
    json!({"version": 1, "state": "active", "changes": [{"kind": "tool", "name": "add_note", "uses": ["notes.create"]}], "project_admins": 1, "model_providers": [{"name": "anthropic", "kind": "anthropic", "key": "needed"}]}),
    json!({"version": 2, "state": "refused", "refusal": "the manifest answered differently on a second read", "changes": [], "project_admins": 1, "model_providers": []})
))]
pub struct VersionBody {
    #[schema(minimum = 1)]
    pub version: u32,
    #[schema(schema_with = version_states)]
    pub state: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
    pub changes: Vec<ChangeBody>,
    pub project_admins: u32,
    pub model_providers: Vec<ModelProviderBody>,
}

/// A model provider the version declares. It waits for no approval; a project admin enters its
/// key in console, and a key entered under its name for another kind counts as `needed`.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ModelProvider, examples(json!({"name": "anthropic", "kind": "anthropic", "key": "needed"})))]
pub struct ModelProviderBody {
    pub name: String,
    pub kind: ProviderKind,
    #[schema(schema_with = key_states)]
    pub key: String,
}

impl From<ModelProvider> for ModelProviderBody {
    fn from(provider: ModelProvider) -> Self {
        Self {
            name: provider.name,
            kind: provider.kind,
            key: provider.key.as_str().to_owned(),
        }
    }
}

impl From<VersionView> for VersionBody {
    fn from(view: VersionView) -> Self {
        Self {
            version: view.number,
            state: view.state.as_str().to_owned(),
            refusal: view.refusal,
            changes: view.changes.into_iter().map(ChangeBody::from).collect(),
            project_admins: view.project_admins,
            model_providers: view
                .model_providers
                .into_iter()
                .map(ModelProviderBody::from)
                .collect(),
        }
    }
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(upload_handler))
        .layer(DefaultBodyLimit::max(UPLOAD_LIMIT_BYTES))
        .routes(routes!(read_handler))
}

fn refusal(error: &DeployError) -> Response {
    match error {
        DeployError::Unauthorized => platform_error(
            StatusCode::UNAUTHORIZED,
            "no valid deploy credential for this project",
        ),
        DeployError::NotFound => platform_error(StatusCode::NOT_FOUND, "no such version"),
        DeployError::TooLarge => platform_error(StatusCode::PAYLOAD_TOO_LARGE, error.to_string()),
        DeployError::Store(_) => internal(),
    }
}

/// Adds a version from its bundle; it starts building.
#[utoipa::path(
    post,
    path = "/v1/projects/{project}/versions",
    operation_id = "uploadVersion",
    security(("deploy" = [])),
    params(("project" = String, Path, format = "uuid")),
    request_body = NewVersionBody,
    responses(
        (status = 202, description = "Added; it builds.", body = AcceptedBody),
        (status = 401, description = "No valid deploy credential for this project.", body = PlatformError),
        (status = 413, description = "The bundle is larger than 8 MiB.", body = PlatformError),
    ),
)]
async fn upload_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(body): Json<NewVersionBody>,
) -> Response {
    let Ok(project) = ProjectId::parse(&project) else {
        return refusal(&DeployError::Unauthorized);
    };
    let secret = bearer(&headers).unwrap_or_default();
    match upload(
        &platform.deploys,
        &platform.tenancy,
        &project,
        secret,
        &body.bundle,
    )
    .await
    {
        Ok(version) => (StatusCode::ACCEPTED, Json(AcceptedBody { version })).into_response(),
        Err(error) => refusal(&error),
    }
}

/// A version, how its build went, and what waits for a project admin.
#[utoipa::path(
    get,
    path = "/v1/projects/{project}/versions/{version}",
    operation_id = "readVersion",
    security(("deploy" = [])),
    params(
        ("project" = String, Path, format = "uuid"),
        ("version" = u32, Path, minimum = 1),
    ),
    responses(
        (status = 200, description = "The version.", body = VersionBody),
        (status = 401, description = "No valid deploy credential for this project.", body = PlatformError),
        (status = 404, description = "No such version.", body = PlatformError),
    ),
)]
async fn read_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path((project, version)): Path<(String, String)>,
) -> Response {
    let Ok(project) = ProjectId::parse(&project) else {
        return refusal(&DeployError::Unauthorized);
    };
    let Ok(number) = version.parse::<u32>() else {
        return refusal(&DeployError::NotFound);
    };
    let secret = bearer(&headers).unwrap_or_default();
    match read_version(
        (&platform.deploys, &platform.tenancy, &platform.credentials),
        &project,
        secret,
        number,
    )
    .await
    {
        Ok(view) => Json(VersionBody::from(view)).into_response(),
        Err(error) => refusal(&error),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::super::wire::ChangeBody;
    use super::{AcceptedBody, ModelProviderBody, NewVersionBody, VersionBody};

    const DEPLOY: &str = "external/deploy.openapi.json";

    #[test]
    fn its_bodies_match_the_deploy_contract() {
        round_trips::<NewVersionBody>(DEPLOY, "NewVersion");
        round_trips::<AcceptedBody>(DEPLOY, "VersionAccepted");
        round_trips::<VersionBody>(DEPLOY, "Version");
        round_trips::<ChangeBody>(DEPLOY, "Change");
        round_trips::<ModelProviderBody>(DEPLOY, "ModelProvider");
    }
}
