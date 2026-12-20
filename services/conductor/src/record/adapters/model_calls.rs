//! The record-before-sending API's routes for model calls, for `egress`: a model call is recorded
//! before it leaves, only as the current model step of a running turn, on the newest version's
//! provider and model for its agent, with a live key for the provider's name and kind; and its
//! outcome once, with its usage. Every value is checked here, before anything is read.

use axum::Json;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use protocol::{
    Choice, FINGERPRINT_MESSAGES_MAX, Fingerprint, ModelCallOutcome, ModelCallRecord,
    OUTCOME_MAX_BYTES, Outcome,
};
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;

use crate::deploys::{is_model_id, is_name};
use crate::http::{error, internal};
use crate::ids::{AgentSessionId, ProjectId};
use crate::platform::Platform;

use super::super::application::{ModelCallError, OutcomeError, record_model_call, record_outcome};
use super::super::domain::{ModelCall, SessionStep};

/// The longest id a provider gives a tool the model chose, in characters.
const CHOICE_ID_MAX_CHARS: usize = 256;

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(model_call_handler))
        .routes(routes!(outcome_handler).layer(DefaultBodyLimit::max(OUTCOME_MAX_BYTES)))
}

fn is_hash(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn hashed(fingerprint: &Fingerprint) -> bool {
    is_hash(&fingerprint.tools)
        && is_hash(&fingerprint.instructions)
        && fingerprint.messages.len() <= FINGERPRINT_MESSAGES_MAX
        && fingerprint.messages.iter().all(|message| is_hash(message))
}

/// The project and the model call `asked` names, with its fingerprint as the record keeps it;
/// `None` when any of them is malformed.
fn parse(asked: &ModelCallRecord) -> Option<(ProjectId, ModelCall, String)> {
    let named = is_name(&asked.agent) && is_name(&asked.provider.name) && is_model_id(&asked.model);
    if !(named && hashed(&asked.fingerprint)) {
        return None;
    }
    let call = ModelCall {
        session: AgentSessionId::parse(&asked.session_id).ok()?,
        step: SessionStep::model(&asked.session_step)?,
        agent: asked.agent.clone(),
        provider: asked.provider.clone(),
        model: asked.model.clone(),
    };
    let fingerprint = serde_json::to_string(&asked.fingerprint).ok()?;
    Some((ProjectId::parse(&asked.project_id).ok()?, call, fingerprint))
}

/// Writes the record entry of a model call that is about to leave.
#[utoipa::path(
    post,
    path = "/internal/v1/model-calls",
    operation_id = "recordModelCall",
    request_body = ModelCallRecord,
    responses(
        (status = 201, description = "Recorded: the model call may leave.", body = protocol::Recorded),
        (status = 400, description = "Not of the contract's form: an id, a session step, a name, a model's id or a hash is malformed; nothing is recorded.", body = protocol::Error),
        (status = 409, description = "Refused, and recorded with its session and why: the session step is not the current model step of a running turn of the session, the provider and model are not the newest version's for the agent, the provider's key is not live for its name and kind, or the session step is recorded already.", body = protocol::Error),
    ),
)]
async fn model_call_handler(
    State(platform): State<Platform>,
    Json(asked): Json<ModelCallRecord>,
) -> Response {
    let Some((project, call, fingerprint)) = parse(&asked) else {
        return error(
            StatusCode::BAD_REQUEST,
            "not a model call of the contract's form",
        );
    };
    let ports = (
        &platform.record,
        &platform,
        &platform.deploys,
        platform.turns.as_ref(),
    );
    match record_model_call(ports, &project, (&call, &fingerprint)).await {
        Ok(entry_id) => {
            (StatusCode::CREATED, Json(protocol::Recorded { entry_id })).into_response()
        }
        Err(ModelCallError::Refused(refusal)) => error(StatusCode::CONFLICT, refusal.to_string()),
        Err(ModelCallError::Store(_)) => internal(),
    }
}

fn chosen(choice: &Choice) -> bool {
    is_name(&choice.tool) && (1..=CHOICE_ID_MAX_CHARS).contains(&choice.id.chars().count())
}

/// Writes the outcome of a recorded model call, once.
#[utoipa::path(
    post,
    path = "/internal/v1/records/{entry_id}/outcome",
    operation_id = "recordOutcome",
    params(("entry_id" = i64, Path, minimum = 1, description = "The model call's entry.")),
    request_body = Outcome,
    responses(
        (status = 201, description = "Recorded, with the answer's usage, and the session's turn queued again; the outcome's entry.", body = protocol::Recorded),
        (status = 400, description = "Not of the contract's form: a tool the model chose has a malformed name or id.", body = protocol::Error),
        (status = 404, description = "No model call is recorded as that entry in that project.", body = protocol::Error),
        (status = 409, description = "The model call has its outcome already, or was marked uncertain; nothing changes.", body = protocol::Error),
    ),
)]
async fn outcome_handler(
    State(platform): State<Platform>,
    Path(entry): Path<String>,
    Json(outcome): Json<Outcome>,
) -> Response {
    let not_found = || error(StatusCode::NOT_FOUND, OutcomeError::NotFound.to_string());
    let (Ok(project), Some(entry)) = (
        ProjectId::parse(&outcome.project_id),
        entry.parse::<i64>().ok().filter(|id| *id >= 1),
    ) else {
        return not_found();
    };
    if let ModelCallOutcome::Answered(answer) = &outcome.model_call
        && !answer.choices.iter().all(chosen)
    {
        return error(
            StatusCode::BAD_REQUEST,
            "a tool the model chose is malformed",
        );
    }
    let ports = (
        &platform.record,
        &platform.metering,
        platform.turns.as_ref(),
    );
    match record_outcome(ports, &project, (entry, &outcome.model_call)).await {
        Ok(entry_id) => {
            (StatusCode::CREATED, Json(protocol::Recorded { entry_id })).into_response()
        }
        Err(OutcomeError::NotFound) => not_found(),
        Err(refusal @ OutcomeError::Recorded) => error(StatusCode::CONFLICT, refusal.to_string()),
        Err(OutcomeError::Store(_)) => internal(),
    }
}
