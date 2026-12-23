//! The governance API's routes about deploys: the version that waits for a project admin, with the
//! changes it makes to what was approved, and the project's versions, each with the changes it
//! waited on and who approved them. Every text a builder deployed, such as a tool's description,
//! comes back as a JSON string, data a governance client shows as text and never reads as markup
//! or instructions.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::http::{PlatformError, internal, platform_error};
use crate::identity::{self, ApprovalMade, Governor};
use crate::platform::Platform;

use super::super::application::{Listed, WaitingView, versions, waiting_changes};
use super::http::version_states;
use super::wire::ChangeBody;

/// A tool of the version as the builder deployed it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = DeployedTool, examples(json!({
    "name": "add_note",
    "description": "Adds a note.",
    "uses": ["notes.create"]
})))]
pub struct ToolBody {
    pub name: String,
    /// The builder's text, as deployed.
    pub description: String,
    pub uses: Vec<String>,
}

/// The project's newest version and the changes it makes to what was approved, which wait for a
/// project admin; approving them names the version's id and its manifest's hash.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = WaitingChanges, examples(json!({
    "version_id": "6f1d2c3b-4a5e-4f60-8172-93a4b5c6d7e8",
    "version": 1,
    "manifest_hash": "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08",
    "changes": [{"kind": "tool", "name": "add_note", "uses": ["notes.create"]}],
    "tools": [{"name": "add_note", "description": "Adds a note.", "uses": ["notes.create"]}]
})))]
pub struct WaitingBody {
    #[schema(format = "uuid")]
    pub version_id: String,
    #[schema(minimum = 1)]
    pub version: u32,
    /// The `sha256` of the version's manifest, in lowercase hexadecimal.
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub manifest_hash: String,
    /// What waits for a project admin; empty when nothing does.
    pub changes: Vec<ChangeBody>,
    pub tools: Vec<ToolBody>,
}

impl From<WaitingView> for WaitingBody {
    fn from(view: WaitingView) -> Self {
        Self {
            version_id: view.version.to_string(),
            version: view.number,
            manifest_hash: view.hash,
            changes: view.changes.into_iter().map(ChangeBody::from).collect(),
            tools: view
                .tools
                .into_iter()
                .map(|tool| ToolBody {
                    name: tool.name,
                    description: tool.description,
                    uses: tool.uses,
                })
                .collect(),
        }
    }
}

/// One version of the project: whether it builds, runs or was refused and why, when it was
/// deployed, the changes it waited on for a project admin as its deploy reported them, and who
/// approved them and when, `null` while no one has.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = DeployedVersion, examples(json!({
    "version_id": "6f1d2c3b-4a5e-4f60-8172-93a4b5c6d7e8",
    "version": 1,
    "state": "active",
    "refusal": null,
    "deployed_at": "2026-12-18T09:30:00Z",
    "changes": [{"kind": "tool", "name": "add_note", "uses": ["notes.create"]}],
    "approved_by": "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f",
    "approved_at": "2026-12-18T09:46:00Z"
})))]
pub struct DeployedVersionBody {
    #[schema(format = "uuid")]
    pub version_id: String,
    #[schema(minimum = 1)]
    pub version: u32,
    #[schema(schema_with = version_states)]
    pub state: String,
    /// Why the version was refused, in the platform's words; `null` unless it was.
    #[schema(required = true)]
    pub refusal: Option<String>,
    #[schema(format = "date-time")]
    pub deployed_at: String,
    /// What the version waited on for a project admin when it was deployed; empty when nothing.
    pub changes: Vec<ChangeBody>,
    /// The person who approved the version's changes.
    #[schema(required = true, format = "uuid")]
    pub approved_by: Option<String>,
    #[schema(required = true, format = "date-time")]
    pub approved_at: Option<String>,
}

/// The project's newest versions, newest first.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = DeployedVersions, examples(json!({"versions": []})))]
pub struct DeployedVersionsBody {
    pub versions: Vec<DeployedVersionBody>,
}

impl DeployedVersionBody {
    /// `listed`, with the first approval of its changes among `approvals`.
    fn new(listed: Listed, approvals: &[ApprovalMade]) -> Self {
        let approval = approvals
            .iter()
            .find(|approval| approval.version == listed.version);
        Self {
            version_id: listed.version.to_string(),
            version: listed.number,
            state: listed.state.as_str().to_owned(),
            refusal: listed.refusal,
            deployed_at: listed.deployed_at,
            changes: listed.changes.into_iter().map(ChangeBody::from).collect(),
            approved_by: approval.map(|approval| approval.by.to_string()),
            approved_at: approval.map(|approval| approval.at.clone()),
        }
    }
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(waiting_handler))
        .routes(routes!(versions_handler))
}

/// The project's versions, newest first: what each waited on and who approved it.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/deployed-versions",
    operation_id = "listVersions",
    security(("governance" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The project's newest versions, at most 100.", body = DeployedVersionsBody),
        (status = 401, description = "No governance token of this project that counts, or a cookie beside it.", body = PlatformError),
        (status = 403, description = "The token's person is not a project admin of the project.", body = PlatformError),
    ),
)]
async fn versions_handler(State(platform): State<Platform>, Governor(admin): Governor) -> Response {
    let project = &admin.project;
    let (Ok(listed), Ok(approvals)) = (
        versions(&platform.deploys, project).await,
        identity::approvals(&platform.identity, project).await,
    ) else {
        return internal();
    };
    Json(DeployedVersionsBody {
        versions: listed
            .into_iter()
            .map(|listed| DeployedVersionBody::new(listed, &approvals))
            .collect(),
    })
    .into_response()
}

/// The version that waits for a project admin, and its changes.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/changes",
    operation_id = "readWaitingChanges",
    security(("governance" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The newest version and what of it waits.", body = WaitingBody),
        (status = 401, description = "No governance token of this project that counts, or a cookie beside it.", body = PlatformError),
        (status = 403, description = "The token's person is not a project admin of the project.", body = PlatformError),
        (status = 404, description = "The project has no running version.", body = PlatformError),
    ),
)]
async fn waiting_handler(State(platform): State<Platform>, Governor(admin): Governor) -> Response {
    let found = waiting_changes(&platform.deploys, &platform.governance, &admin.project).await;
    match found {
        Ok(Some(view)) => Json(WaitingBody::from(view)).into_response(),
        Ok(None) => platform_error(StatusCode::NOT_FOUND, "the project has no running version"),
        Err(_) => internal(),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::{DeployedVersionBody, DeployedVersionsBody, ToolBody, WaitingBody};

    #[test]
    fn its_bodies_match_the_governance_contract() {
        const GOVERNANCE: &str = "external/governance.openapi.json";
        round_trips::<WaitingBody>(GOVERNANCE, "WaitingChanges");
        round_trips::<ToolBody>(GOVERNANCE, "DeployedTool");
        round_trips::<DeployedVersionBody>(GOVERNANCE, "DeployedVersion");
        round_trips::<DeployedVersionsBody>(GOVERNANCE, "DeployedVersions");
    }
}
