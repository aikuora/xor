//! The record-before-sending API `egress` calls before every external call.

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::post,
};
use serde::{Deserialize, Serialize};

use crate::http::{RequestBody, error, internal};
use crate::platform::Platform;

use super::super::application::{RecordError, record_call};

/// A run's call with its request, as `contracts/internal/signed-request` names it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CallBody {
    pub request: RequestBody,
    pub body: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedBody {
    pub entry_id: i64,
}

pub fn internal_router() -> Router<Platform> {
    Router::new().route("/internal/v1/records", post(record_handler))
}

async fn record_handler(State(platform): State<Platform>, Json(call): Json<CallBody>) -> Response {
    let refused = || {
        error(
            StatusCode::CONFLICT,
            "the run is not running, or the call is not its own",
        )
    };
    let Some((project, run, endpoint)) = call.request.parse() else {
        return refused();
    };
    let recorded = record_call(
        &platform.record,
        &platform.runs,
        &project,
        &run,
        (&endpoint, &call.body),
    )
    .await;
    match recorded {
        Ok(entry_id) => (StatusCode::CREATED, Json(RecordedBody { entry_id })).into_response(),
        Err(RecordError::NotItsCall) => refused(),
        Err(RecordError::Store(_)) => internal(),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::{CallBody, RecordedBody};

    #[test]
    fn the_record_matches_its_contract() {
        round_trips::<CallBody>("internal/signed-request/openapi.json", "Call");
        round_trips::<RecordedBody>("internal/record/openapi.json", "Recorded");
    }
}
