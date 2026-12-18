//! The platform API's route for `console` about connectors' credentials: each connector with where
//! its credential stands. Entering and revoking one are admin acts, asked for and performed through
//! identity's routes, and a revocation's state is read through governance's. The route checks the
//! session and the project-admin role again.

use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::http::{PlatformError, internal};
use crate::identity::ProjectAdmin;
use crate::platform::Platform;

use super::super::application::connectors;
use super::super::ports::Entered;

fn states() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["live", "revoked", "none"])
}

/// A connector, and where its credential stands: `live`, `revoked` with none entered since, or
/// `none` entered yet. Never the credential itself.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ConnectorCredential, examples(
    json!({
        "connector": "notes",
        "state": "live",
        "credential_id": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d",
        "entered_by": "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f",
        "entered_at": "2026-12-18T10:00:00Z"
    }),
    json!({
        "connector": "files",
        "state": "none",
        "credential_id": null,
        "entered_by": null,
        "entered_at": null
    })
))]
pub struct ConnectorBody {
    pub connector: String,
    #[schema(schema_with = states)]
    pub state: String,
    /// The credential's id; for a revoked one, its revocation's.
    #[schema(required = true, format = "uuid")]
    pub credential_id: Option<String>,
    /// The person who entered it; `null` for one entered outside console.
    #[schema(required = true, format = "uuid")]
    pub entered_by: Option<String>,
    #[schema(required = true, format = "date-time")]
    pub entered_at: Option<String>,
}

/// The connectors of the project's newest version, and any other a credential was entered for.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ConnectorCredentials, examples(json!({"connectors": []})))]
pub struct ConnectorsBody {
    pub connectors: Vec<ConnectorBody>,
}

fn connector(name: String, entered: Option<Entered>) -> ConnectorBody {
    let Some(entered) = entered else {
        return ConnectorBody {
            connector: name,
            state: "none".to_owned(),
            credential_id: None,
            entered_by: None,
            entered_at: None,
        };
    };
    ConnectorBody {
        connector: name,
        state: entered.state.as_str().to_owned(),
        credential_id: entered.state.id().map(ToString::to_string),
        entered_by: entered.by.map(|person| person.to_string()),
        entered_at: Some(entered.at),
    }
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new().routes(routes!(connectors_handler))
}

/// Each connector, and where its credential stands.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/connectors",
    operation_id = "listConnectorCredentials",
    security(("session" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The connectors.", body = ConnectorsBody),
        (status = 401, description = "No session of this project.", body = PlatformError),
        (status = 403, description = "The session's person is not a project admin of the project.", body = PlatformError),
    ),
)]
async fn connectors_handler(
    State(platform): State<Platform>,
    ProjectAdmin(admin): ProjectAdmin,
) -> Response {
    let Ok(found) = connectors(&platform.credentials, &platform.deploys, &admin.project).await
    else {
        return internal();
    };
    let connectors = found
        .into_iter()
        .map(|(name, entered)| connector(name, entered))
        .collect();
    Json(ConnectorsBody { connectors }).into_response()
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::{ConnectorBody, ConnectorsBody};

    #[test]
    fn its_bodies_match_the_platform_contract() {
        round_trips::<ConnectorBody>("external/platform.openapi.json", "ConnectorCredential");
        round_trips::<ConnectorsBody>("external/platform.openapi.json", "ConnectorCredentials");
    }
}
