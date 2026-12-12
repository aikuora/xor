//! The platform API's approvals.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};

use crate::http::{error, internal};
use crate::ids::{ApprovalId, ProjectId};
use crate::platform::Platform;

use super::super::application::{ApproveError, approve};

/// The answer to an approval, as `contracts/external/platform.openapi.json` names it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApprovalBody {
    pub id: String,
    pub state: String,
}

pub fn router() -> Router<Platform> {
    Router::new().route(
        "/v1/projects/{project_id}/approvals/{approval_id}/approve",
        post(approve_handler),
    )
}

async fn approve_handler(
    State(platform): State<Platform>,
    Path((project, approval)): Path<(String, String)>,
) -> Response {
    let (Ok(project), Ok(approval)) = (ProjectId::parse(&project), ApprovalId::parse(&approval))
    else {
        return error(StatusCode::NOT_FOUND, "no such approval");
    };
    let outcome = approve(
        &platform.governance,
        &platform.record,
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
        Err(ApproveError::NotFound) => error(StatusCode::NOT_FOUND, "no such approval"),
        Err(ApproveError::AlreadyAnswered) => {
            error(StatusCode::CONFLICT, "the approval was already answered")
        }
        Err(ApproveError::Store(_)) => internal(),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::ApprovalBody;

    #[test]
    fn the_approval_matches_the_platform_contract() {
        round_trips::<ApprovalBody>("external/platform.openapi.json", "Approval");
        round_trips::<protocol::Error>("external/platform.openapi.json", "Error");
    }
}
