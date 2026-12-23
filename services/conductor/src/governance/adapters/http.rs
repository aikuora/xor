//! The platform API's approvals, each read and answered only by the end user its tool call acts
//! for, through their platform token, with a node of the tree it was shown in and that tree's
//! version. Every refusal of a known person is recorded with them, within the record's cap.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use protocol::one_of;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::ToSchema;
use utoipa::openapi::schema::Object;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{PlatformError, Sent, internal, json_body, platform_error};
use crate::identity::{Acting, Bearer};
use crate::ids::ApprovalId;
use crate::platform::Platform;
use crate::trees::{InterfaceTree, example_tree};

use super::super::application::{
    AnswerError, ShowError, ShownApproval, answer, refuse, show_approval,
};
use super::super::domain::{ApprovalState, Conflict};

/// The longest node id an answer may name; every node of a tree has a shorter one.
const NODE_MAX_CHARS: usize = 128;
/// Why a read or an answer was refused, as the record keeps it.
const NOT_FOUND: &str = "not_found";
const INVALID: &str = "invalid";

fn approval_states() -> Object {
    one_of(&ApprovalState::ALL.map(ApprovalState::as_str))
}

/// A pending approval, shown in the example tree.
fn approval_example() -> Value {
    json!({
        "id": "9d8e1b52-3f0a-4c6b-a1e7-7f2d5c3b9e10",
        "state": "pending",
        "tree": example_tree(),
    })
}

/// An approval as the person who answers it reads it: where it stands, and the tree it is shown
/// in, whose version and one of whose action nodes answer it.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Approval, examples(approval_example))]
pub struct ApprovalBody {
    #[schema(format = "uuid")]
    pub id: String,
    #[schema(schema_with = approval_states)]
    pub state: String,
    pub tree: InterfaceTree,
}

/// An answer: the version of the tree it was shown in, and the id of the action node chosen.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = AnswerRequest, examples(json!({"tree_version": 1, "node": "approve"})))]
pub struct AnswerBody {
    #[schema(minimum = 1)]
    pub tree_version: u32,
    #[schema(min_length = 1, max_length = 128)]
    pub node: String,
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(read_handler))
        .routes(routes!(answer_handler))
        .merge(super::console::router())
}

fn body(approval: &ApprovalId, shown: ShownApproval) -> Response {
    Json(ApprovalBody {
        id: approval.to_string(),
        state: shown.state.as_str().to_owned(),
        tree: shown.tree,
    })
    .into_response()
}

/// Records `acting`'s refusal for `reason`, then gives `refused`; a token that no longer counts
/// gets its 401 instead, and a refusal the record cannot keep is an internal error.
async fn refused(
    platform: &Platform,
    acting: &Acting,
    reason: &str,
    refused: Response,
) -> Response {
    match refuse(platform, acting, reason).await {
        Ok(()) => refused,
        Err(error) => error.into_response(),
    }
}

fn no_such_approval() -> Response {
    platform_error(StatusCode::NOT_FOUND, "no such approval")
}

/// Reads an approval of a call a run waits on, and the tree it is shown in, as the person the run
/// acts for: the one who asked for its tool call, or whose session's agent did. A tool call with
/// no session shows its tree here; one past its lifetime is read expired, and its run ends so.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/approvals/{approval_id}",
    operation_id = "readApproval",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("approval_id" = String, Path, format = "uuid"),
    ),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The approval and its tree.", body = ApprovalBody),
        (status = 401, description = "No platform token of the project that counts, or console's cookie in its place.", body = PlatformError),
        (status = 404, description = "No such approval for the token's person to answer.", body = PlatformError),
    ),
)]
async fn read_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    Path((_, approval)): Path<(String, String)>,
) -> Response {
    let Ok(approval) = ApprovalId::parse(&approval) else {
        return refused(&platform, &acting, NOT_FOUND, no_such_approval()).await;
    };
    let ports = (&platform.governance, &platform.trees, &platform, &platform);
    match show_approval(ports, &acting, &approval).await {
        Ok(shown) => body(&approval, shown),
        Err(ShowError::NotFound) => {
            refused(&platform, &acting, NOT_FOUND, no_such_approval()).await
        }
        Err(ShowError::Acting(error)) => error.into_response(),
        Err(ShowError::Store(_)) => internal(),
    }
}

/// Answers a pending approval as the person the run acts for, with the id of an action node of the
/// tree it was shown in and that tree's version; conductor takes the answer from its own copy of
/// the tree. Approving lets the call leave, queueing the run again once its attempt ended waiting;
/// rejecting ends the run as rejected, and nothing leaves.
#[utoipa::path(
    post,
    path = "/v1/projects/{project_id}/approvals/{approval_id}/answer",
    operation_id = "answerApproval",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("approval_id" = String, Path, format = "uuid"),
    ),
    request_body = AnswerBody,
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Answered.", body = ApprovalBody),
        (status = 400, description = "The body is not a tree version and a node.", body = PlatformError),
        (status = 401, description = "No platform token of the project that counts, or console's cookie in its place.", body = PlatformError),
        (status = 404, description = "No such approval for the token's person to answer.", body = PlatformError),
        (status = 409, description = "The approval was answered, expired or cancelled, the version named is not its tree's, or the node is no action of it.", body = PlatformError),
    ),
)]
async fn answer_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    Path((_, approval)): Path<(String, String)>,
    sent: Sent,
) -> Response {
    let Ok(approval) = ApprovalId::parse(&approval) else {
        return refused(&platform, &acting, NOT_FOUND, no_such_approval()).await;
    };
    let sent = match json_body::<AnswerBody>(sent) {
        Ok(sent) if sent.tree_version > 0 && (1..=NODE_MAX_CHARS).contains(&sent.node.len()) => {
            sent
        }
        Ok(_) => {
            let invalid =
                platform_error(StatusCode::BAD_REQUEST, "the body is not one such request");
            return refused(&platform, &acting, INVALID, invalid).await;
        }
        Err(invalid) => return refused(&platform, &acting, INVALID, invalid).await,
    };
    let ports = (&platform.governance, &platform.trees, &platform, &platform);
    let given = (sent.tree_version, sent.node.as_str());
    match answer(ports, &acting, &approval, given).await {
        Ok(shown) => body(&approval, shown),
        Err(AnswerError::NotFound) => {
            refused(&platform, &acting, NOT_FOUND, no_such_approval()).await
        }
        Err(AnswerError::Conflict(conflict)) => {
            let answered = platform_error(StatusCode::CONFLICT, conflict_message(conflict));
            refused(&platform, &acting, conflict.as_str(), answered).await
        }
        Err(AnswerError::Acting(error)) => error.into_response(),
        Err(AnswerError::Store(_)) => internal(),
    }
}

fn conflict_message(conflict: Conflict) -> &'static str {
    match conflict {
        Conflict::Answered => "the approval was already answered",
        Conflict::Expired => "the approval expired",
        Conflict::Cancelled => "the approval was cancelled",
        Conflict::Version => "the tree version is not the one the approval is shown in",
        Conflict::Node => "the node is no answer of the approval's tree",
    }
}

#[cfg(test)]
mod tests {
    use crate::http::PlatformError;
    use crate::http::contract::round_trips;

    use super::{AnswerBody, ApprovalBody};

    #[test]
    fn the_approval_matches_the_platform_contract() {
        round_trips::<ApprovalBody>("external/platform.openapi.json", "Approval");
        round_trips::<AnswerBody>("external/platform.openapi.json", "AnswerRequest");
        round_trips::<PlatformError>("external/platform.openapi.json", "Error");
    }
}
