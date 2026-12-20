//! The platform API's approvals.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use protocol::one_of;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa::openapi::schema::Object;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{PlatformError, internal, platform_error};
use crate::ids::{ApprovalId, ProjectId};
use crate::platform::Platform;

use super::super::application::{ApproveError, approve};

fn approved() -> Object {
    one_of(&["approved"])
}

/// An approval, once answered.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Approval, examples(json!({"id": "9d8e1b52-3f0a-4c6b-a1e7-7f2d5c3b9e10", "state": "approved"})))]
pub struct ApprovalBody {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(schema_with = approved)]
    pub state: String,
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(approve_handler))
        .merge(super::console::router())
}

/// Approves a pending approval; its tool call is queued to run.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/approvals/{approval_id}/approve",
    operation_id = "approve",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("approval_id" = String, Path, format = "uuid"),
    ),
    responses(
        (status = 200, description = "Approved.", body = ApprovalBody),
        (status = 404, description = "No such approval.", body = PlatformError),
        (status = 409, description = "The approval was already answered.", body = PlatformError),
    ),
)]
async fn approve_handler(
    State(platform): State<Platform>,
    Path((project, approval)): Path<(String, String)>,
) -> Response {
    let (Ok(project), Ok(approval)) = (ProjectId::parse(&project), ApprovalId::parse(&approval))
    else {
        return platform_error(StatusCode::NOT_FOUND, "no such approval");
    };
    let outcome = approve(
        &platform.governance,
        &platform,
        &platform.runs,
        &project,
        &approval,
    )
    .await;
    match outcome {
        Ok(()) => Json(ApprovalBody {
            id: approval.to_string(),
            state: "approved".to_owned(),
        })
        .into_response(),
        Err(ApproveError::NotFound) => platform_error(StatusCode::NOT_FOUND, "no such approval"),
        Err(ApproveError::AlreadyAnswered) => {
            platform_error(StatusCode::CONFLICT, "the approval was already answered")
        }
        Err(ApproveError::Store(_)) => internal(),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use crate::http::PlatformError;

    use super::ApprovalBody;

    #[test]
    fn the_approval_matches_the_platform_contract() {
        round_trips::<ApprovalBody>("external/platform.openapi.json", "Approval");
        round_trips::<PlatformError>("external/platform.openapi.json", "Error");
    }
}
