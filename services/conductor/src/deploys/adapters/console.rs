//! The platform API's route for `console` about deploys: the version that waits for a project
//! admin, with the changes it makes to what was approved. Every text a builder deployed, such as a
//! tool's description, comes back as a JSON string, data the console shows as text and never reads
//! as markup or instructions.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::http::{PlatformError, internal, platform_error};
use crate::identity::ProjectAdmin;
use crate::platform::Platform;

use super::super::application::{WaitingView, waiting_changes};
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

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new().routes(routes!(waiting_handler))
}

/// The version that waits for a project admin, and its changes.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/changes",
    operation_id = "readWaitingChanges",
    security(("session" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The newest version and what of it waits.", body = WaitingBody),
        (status = 401, description = "No session of this project.", body = PlatformError),
        (status = 403, description = "The session's person is not a project admin of the project.", body = PlatformError),
        (status = 404, description = "The project has no running version.", body = PlatformError),
    ),
)]
async fn waiting_handler(
    State(platform): State<Platform>,
    ProjectAdmin(admin): ProjectAdmin,
) -> Response {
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

    use super::{ToolBody, WaitingBody};

    #[test]
    fn its_bodies_match_the_platform_contract() {
        round_trips::<WaitingBody>("external/platform.openapi.json", "WaitingChanges");
        round_trips::<ToolBody>("external/platform.openapi.json", "DeployedTool");
    }
}
