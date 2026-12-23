//! The platform API's route for `console` about the apps a project trusts: each trusted issuer
//! with its apps' client ids, who added each and when. Adding and removing an app are admin acts,
//! asked for and performed through identity's routes. The route checks the session and the
//! project-admin role again.

use axum::Json;
use axum::extract::State;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{PlatformError, internal};
use crate::identity::Governor;
use crate::platform::Platform;

use super::super::application::{apps, trusted_issuers};
use super::super::domain::App;

/// An app of an issuer: its client id there, the person who added it, and when.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = TrustedApp, examples(json!({
    "client_id": "notes-web",
    "added_by": "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f",
    "added_at": "2026-12-22T10:00:00Z"
})))]
pub struct AppBody {
    pub client_id: String,
    #[schema(format = "uuid")]
    pub added_by: String,
    #[schema(format = "date-time")]
    pub added_at: String,
}

/// A trusted issuer, and the apps of it the project trusts, by client id.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = IssuerApps, examples(json!({"issuer": "https://accounts.acme.example", "apps": []})))]
pub struct IssuerAppsBody {
    pub issuer: String,
    pub apps: Vec<AppBody>,
}

/// Each issuer the project trusts, in order, with its apps.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Apps, examples(json!({"issuers": []})))]
pub struct AppsBody {
    pub issuers: Vec<IssuerAppsBody>,
}

/// Each of `issuers` with the apps of `listed` at it.
fn by_issuer(issuers: Vec<String>, listed: &[App]) -> AppsBody {
    let issuers = issuers
        .into_iter()
        .map(|issuer| IssuerAppsBody {
            apps: listed
                .iter()
                .filter(|app| app.issuer == issuer)
                .map(|app| AppBody {
                    client_id: app.client_id.clone(),
                    added_by: app.added_by.to_string(),
                    added_at: app.added_at.clone(),
                })
                .collect(),
            issuer,
        })
        .collect();
    AppsBody { issuers }
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new().routes(routes!(apps_handler))
}

/// Each trusted issuer with the apps of it the project trusts, who added each and when.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/apps",
    operation_id = "listApps",
    security(("governance" = []), ("session" = [])),
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The trusted issuers and their apps.", body = AppsBody),
        (status = 401, description = "No governance token or session of this project, or both.", body = PlatformError),
        (status = 403, description = "The session's person is not a project admin of the project.", body = PlatformError),
    ),
)]
async fn apps_handler(
    State(platform): State<Platform>,
    Governor(admin): Governor,
) -> Result<Json<AppsBody>, Response> {
    let project = &admin.project;
    let issuers = trusted_issuers(&platform.tenancy, project)
        .await
        .map_err(|_| internal())?;
    let listed = apps(&platform.tenancy, project)
        .await
        .map_err(|_| internal())?;
    Ok(Json(by_issuer(issuers, &listed)))
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::{AppBody, AppsBody, IssuerAppsBody};

    #[test]
    fn its_bodies_match_the_governance_contract() {
        round_trips::<AppBody>("external/governance.openapi.json", "TrustedApp");
        round_trips::<IssuerAppsBody>("external/governance.openapi.json", "IssuerApps");
        round_trips::<AppsBody>("external/governance.openapi.json", "Apps");
    }
}
