//! The events API's pages, with the operator credential: an operator's events by position, across
//! every project it runs, and one project's by `seq`, each from after a cursor retention has not
//! passed.

use axum::{
    Json,
    extract::{Path, Query, State, rejection::QueryRejection},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{PlatformError, internal, platform_error};
use crate::platform::Platform;
use crate::tenancy::{operated_by, operating};

use super::super::application::read_feed;
use super::super::domain::{Event, GONE, PAGE_DEFAULT, PAGE_MAX, Read, Reader};
use super::stream;

/// Which events to read: those after `after`, at most `limit`.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FeedQuery {
    /// The cursor: the `position` of the last event read, or its `seq` on a project's routes.
    /// Without it, the page starts at the oldest event kept.
    #[param(minimum = 0)]
    pub after: Option<i64>,
    /// From 1 to 500; 100 by default.
    #[param(minimum = 1, maximum = 500)]
    pub limit: Option<u32>,
}

/// A page of events, oldest first, and the cursor to read the next one from.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = EventPage, examples(json!({
    "events": [{
        "specversion": "1.0",
        "id": "88",
        "source": "https://xor.acme.example/v1/projects/7a1c3e5f-0000-4000-8000-000000000001",
        "type": "xor.project.created",
        "time": "2026-12-23T05:40:01.000001Z",
        "datacontenttype": "application/json",
        "seq": "1",
        "position": "1041",
        "data": {"operator": "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94"}
    }],
    "next": "1041"
})))]
pub struct EventPageBody {
    pub events: Vec<Event>,
    /// The last event's `position`, or its `seq` on a project's routes, in decimal digits; with no
    /// event, the cursor read from.
    #[schema(pattern = "^[0-9]+$")]
    pub next: String,
}

/// Retention deleted the events after the cursor, which can no longer be read from.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = EventsGone, examples(json!({"error": "events.gone", "oldest": "1042"})))]
pub struct GoneBody {
    /// Always `events.gone`.
    pub error: String,
    /// The `position` of the oldest event kept, or its `seq` on a project's routes, in decimal
    /// digits; null when none is kept.
    #[schema(required = true, pattern = "^[0-9]+$")]
    pub oldest: Option<String>,
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(events_handler))
        .routes(routes!(project_events_handler))
        .merge(stream::router())
}

/// The answer to a cursor retention passed.
pub(super) fn gone(oldest: Option<i64>) -> Response {
    let body = GoneBody {
        error: GONE.to_owned(),
        oldest: oldest.map(|oldest| oldest.to_string()),
    };
    (StatusCode::GONE, Json(body)).into_response()
}

/// The page `reader` reads as `query` asks.
async fn page(
    platform: &Platform,
    reader: &Reader,
    query: Result<Query<FeedQuery>, QueryRejection>,
) -> Response {
    let asked = query.ok().and_then(|Query(query)| {
        let limit = query.limit.unwrap_or(PAGE_DEFAULT);
        let after = query.after.filter(|after| *after < 0);
        (after.is_none() && (1..=PAGE_MAX).contains(&limit)).then_some((query.after, limit))
    });
    let Some(asked) = asked else {
        return platform_error(
            StatusCode::BAD_REQUEST,
            "`after` must be a cursor from 0, and `limit` from 1 to 500",
        );
    };
    match read_feed(&platform.events, reader, asked).await {
        Ok(Read::Page { events, next }) => Json(EventPageBody {
            events: events.into_iter().map(|(_, event)| event).collect(),
            next: next.to_string(),
        })
        .into_response(),
        Ok(Read::Gone { oldest }) => gone(oldest),
        Err(_) => internal(),
    }
}

/// Reads the events of every project the operator runs after a position, in the order the engine
/// kept them.
#[utoipa::path(
    get,
    path = "/v1/events",
    operation_id = "readEvents",
    params(FeedQuery),
    security(("operator" = [])),
    responses(
        (status = 200, description = "The events after `after`, by position, at most `limit`.", body = EventPageBody),
        (status = 400, description = "`after` is negative, or `limit` is outside 1 to 500.", body = PlatformError),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 410, description = "`after` is below the highest position retention deleted.", body = GoneBody),
    ),
)]
async fn events_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    query: Result<Query<FeedQuery>, QueryRejection>,
) -> Response {
    match operating(&platform, &headers).await {
        Ok(operator) => page(&platform, &Reader::Engine(operator), query).await,
        Err(refused) => refused,
    }
}

/// Reads the events of a project the operator runs after a `seq`, in the order its record kept
/// them.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/events",
    operation_id = "readProjectEvents",
    params(("project_id" = String, Path, format = "uuid"), FeedQuery),
    security(("operator" = [])),
    responses(
        (status = 200, description = "The project's events after `after`, by `seq`, at most `limit`.", body = EventPageBody),
        (status = 400, description = "`after` is negative, or `limit` is outside 1 to 500.", body = PlatformError),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 404, description = "No such project of this operator.", body = PlatformError),
        (status = 410, description = "`after` is below the highest `seq` retention deleted in the project.", body = GoneBody),
    ),
)]
async fn project_events_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path(project): Path<String>,
    query: Result<Query<FeedQuery>, QueryRejection>,
) -> Response {
    match operated_by(&platform, &headers, &project).await {
        Ok((operator, project)) => {
            page(&platform, &Reader::Project(operator, project), query).await
        }
        Err(refused) => refused,
    }
}
