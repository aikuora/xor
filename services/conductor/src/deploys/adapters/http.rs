//! The deploy API: a builder, with a deploy credential of the project, uploads a version's bundle
//! and reads how its build went, what waits for a project admin, who deployed it, and what its
//! review still needs.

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
/// project admin, how many project admins the project has, its invited first one included, each
/// model provider it declares, with whether its key is entered for that name and kind, who deployed
/// it, and what its review still needs.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Version, examples(
    json!({"version": 1, "state": "active", "changes": [{"kind": "tool", "name": "add_note", "uses": ["notes.create"]}], "project_admins": 2, "model_providers": [{"name": "anthropic", "kind": "anthropic", "key": "needed"}], "deployed_by": "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94", "review": {"required": true, "approvals": 0, "needed": 1}}),
    json!({"version": 2, "state": "refused", "refusal": "the manifest answered differently on a second read", "changes": [], "project_admins": 1, "model_providers": [], "deployed_by": null, "review": {"required": false, "approvals": 0, "needed": 0}})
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
    /// The person the deploy credential it was uploaded with names, by the engine's opaque id;
    /// `null` for a deploy that named no one, as one from CI.
    #[schema(required = true, format = "uuid")]
    pub deployed_by: Option<String>,
    pub review: ReviewBody,
}

/// What approving the version's changes takes under the project's review setting: whether the
/// setting requires a review, how many project admins' approvals its changes hold that did not yet
/// pass them, and how many more they need, none once they no longer wait. While it is required, a
/// project admin other than the person who deployed the version passes them, and two different
/// ones those of a deploy that named no one.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = VersionReview, examples(json!({"required": true, "approvals": 1, "needed": 1})))]
pub struct ReviewBody {
    pub required: bool,
    #[schema(minimum = 0)]
    pub approvals: u32,
    #[schema(minimum = 0)]
    pub needed: u32,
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
            deployed_by: view.deployed_by.map(|person| person.to_string()),
            review: ReviewBody {
                required: view.review.required,
                approvals: view.review.approvals,
                needed: view.review.needed,
            },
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
    let stores = (&platform.deploys, &platform.tenancy, &platform.record);
    match upload(stores, &project, secret, &body.bundle).await {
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
    let reading = (
        &platform.deploys,
        &platform.tenancy,
        &platform.credentials,
        &platform.governance,
    );
    match read_version(reading, &project, secret, number).await {
        Ok(view) => Json(VersionBody::from(view)).into_response(),
        Err(error) => refusal(&error),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::super::wire::ChangeBody;
    use super::{AcceptedBody, ModelProviderBody, NewVersionBody, ReviewBody, VersionBody};

    const DEPLOY: &str = "external/deploy.openapi.json";

    #[test]
    fn its_bodies_match_the_deploy_contract() {
        round_trips::<NewVersionBody>(DEPLOY, "NewVersion");
        round_trips::<AcceptedBody>(DEPLOY, "VersionAccepted");
        round_trips::<VersionBody>(DEPLOY, "Version");
        round_trips::<ChangeBody>(DEPLOY, "Change");
        round_trips::<ModelProviderBody>(DEPLOY, "ModelProvider");
        round_trips::<ReviewBody>(DEPLOY, "VersionReview");
    }
}
