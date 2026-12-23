//! The governance API's routes about credentials: each connector with where its credential stands,
//! and each declared model provider with where its key stands. Entering and revoking either are
//! admin acts, asked for and performed through identity's routes, and a revocation's state is read
//! through governance's. Each route checks the governance token and the project-admin role again.

use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::http::{PlatformError, internal};
use crate::identity::Governor;
use crate::platform::Platform;

use protocol::{ModelProvider, ProviderKind};

use super::super::application::{connectors, model_providers};
use super::super::domain::CredentialState;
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
    /// The person who entered it; `null` for one no project admin entered.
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

fn key_states() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["entered", "revoked", "needed"])
}

/// A model provider the newest version declares, by its name and kind, and where its key stands
/// for that name and kind: `entered` while one is live, `revoked` when the newest was revoked and
/// none entered since, and `needed` when none was ever entered for that kind, even if one was for
/// another. Never the key itself.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ModelProviderKey, examples(
    json!({
        "name": "anthropic",
        "kind": "anthropic",
        "key": "entered",
        "credential_id": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d",
        "entered_by": "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f",
        "entered_at": "2026-12-18T10:00:00Z"
    }),
    json!({
        "name": "billing",
        "kind": "openai",
        "key": "needed",
        "credential_id": null,
        "entered_by": null,
        "entered_at": null
    })
))]
pub struct ModelProviderBody {
    pub name: String,
    pub kind: ProviderKind,
    #[schema(schema_with = key_states)]
    pub key: String,
    /// The key's id; for a revoked one, its revocation's.
    #[schema(required = true, format = "uuid")]
    pub credential_id: Option<String>,
    #[schema(required = true, format = "uuid")]
    pub entered_by: Option<String>,
    #[schema(required = true, format = "date-time")]
    pub entered_at: Option<String>,
}

/// The model providers of the project's newest version.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ModelProviderKeys, examples(json!({"model_providers": []})))]
pub struct ModelProvidersBody {
    pub model_providers: Vec<ModelProviderBody>,
}

fn model_provider(provider: ModelProvider, entered: Option<Entered>) -> ModelProviderBody {
    let key = match entered.as_ref().map(|each| &each.state) {
        Some(CredentialState::Live(_)) => "entered",
        Some(CredentialState::Revoked(_)) => "revoked",
        Some(CredentialState::None) | None => "needed",
    };
    ModelProviderBody {
        name: provider.name,
        kind: provider.kind,
        key: key.to_owned(),
        credential_id: entered
            .as_ref()
            .and_then(|each| each.state.id().map(ToString::to_string)),
        entered_by: entered
            .as_ref()
            .and_then(|each| each.by.as_ref().map(ToString::to_string)),
        entered_at: entered.map(|each| each.at),
    }
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(connectors_handler))
        .routes(routes!(model_providers_handler))
}

/// Each connector, and where its credential stands.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/connectors",
    operation_id = "listConnectorCredentials",
    security(("governance" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The connectors.", body = ConnectorsBody),
        (status = 401, description = "No governance token of this project that counts, or a cookie beside it.", body = PlatformError),
        (status = 403, description = "The token's person is not a project admin of the project.", body = PlatformError),
    ),
)]
async fn connectors_handler(
    State(platform): State<Platform>,
    Governor(admin): Governor,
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

/// Each model provider the newest version declares, and where its key stands.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/model-providers",
    operation_id = "listModelProviders",
    security(("governance" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The model providers.", body = ModelProvidersBody),
        (status = 401, description = "No governance token of this project that counts, or a cookie beside it.", body = PlatformError),
        (status = 403, description = "The token's person is not a project admin of the project.", body = PlatformError),
    ),
)]
async fn model_providers_handler(
    State(platform): State<Platform>,
    Governor(admin): Governor,
) -> Response {
    let found = model_providers(&platform.credentials, &platform.deploys, &admin.project).await;
    let Ok(found) = found else {
        return internal();
    };
    let model_providers = found
        .into_iter()
        .map(|(provider, entered)| model_provider(provider, entered))
        .collect();
    Json(ModelProvidersBody { model_providers }).into_response()
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::{ConnectorBody, ConnectorsBody, ModelProviderBody, ModelProvidersBody};

    #[test]
    fn its_bodies_match_the_governance_contract() {
        round_trips::<ConnectorBody>("external/governance.openapi.json", "ConnectorCredential");
        round_trips::<ConnectorsBody>("external/governance.openapi.json", "ConnectorCredentials");
        round_trips::<ModelProviderBody>("external/governance.openapi.json", "ModelProviderKey");
        round_trips::<ModelProvidersBody>("external/governance.openapi.json", "ModelProviderKeys");
    }
}
