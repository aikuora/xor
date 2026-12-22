//! The operation API's usage: what a project used over a period, per meter and kind and per
//! person who asked, only for the operator who made the project.

use axum::Json;
use axum::extract::{Path, Query, State, rejection::QueryRejection};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::http::{PlatformError, internal, platform_error};
use crate::platform::Platform;
use crate::tenancy::operated_project;

use super::super::application::usage_in;
use super::super::domain::{Kind, Meter, Period, Total};

fn meters() -> utoipa::openapi::schema::Object {
    protocol::one_of(&Meter::ALL.map(Meter::as_str))
}

fn kinds() -> utoipa::openapi::schema::Object {
    protocol::one_of(&Kind::ALL.map(Kind::as_str))
}

/// What one person who asked used of a meter's kind.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = PersonUsage, examples(json!({
    "person_id": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d",
    "quantity": 2
})))]
pub struct PersonUsageBody {
    /// The person, as a platform token names them in `sub`; null for usage metered before the
    /// platform knew who asked.
    #[schema(required = true, format = "uuid")]
    pub person_id: Option<String>,
    #[schema(minimum = 1)]
    pub quantity: u64,
}

/// What the project used of one kind of a meter in the period, in all and per person who asked:
/// `model_tokens` by kind of token, `executions` as `tool_call` and `external_call`, and
/// `compute` as the `milliseconds` its runs' attempts spent in `sandbox`.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = UsageTotal, examples(json!({
    "meter": "executions",
    "kind": "tool_call",
    "quantity": 2,
    "people": [{"person_id": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d", "quantity": 2}]
})))]
pub struct UsageTotalBody {
    #[schema(schema_with = meters)]
    pub meter: String,
    #[schema(schema_with = kinds)]
    pub kind: String,
    #[schema(minimum = 1)]
    pub quantity: u64,
    pub people: Vec<PersonUsageBody>,
}

/// A project's usage in a period, from `from`, included, to `to`, excluded, by when each unit was
/// metered: one total per meter and kind it used, so a kind it did not use is absent.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = ProjectUsage, examples(json!({
    "from": "2026-12-01T00:00:00Z",
    "to": "2027-01-01T00:00:00Z",
    "totals": [
        {"meter": "compute", "kind": "milliseconds", "quantity": 412,
         "people": [{"person_id": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d", "quantity": 412}]},
        {"meter": "model_tokens", "kind": "input", "quantity": 1830,
         "people": [{"person_id": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d", "quantity": 1530},
                    {"person_id": null, "quantity": 300}]}
    ]
})))]
pub struct ProjectUsageBody {
    #[schema(format = "date-time")]
    pub from: String,
    #[schema(format = "date-time")]
    pub to: String,
    pub totals: Vec<UsageTotalBody>,
}

/// The period to read.
#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct UsageQuery {
    /// The period's first moment, included, as RFC 3339 writes it, such as
    /// `2026-12-01T00:00:00Z`; a `+` of an offset is sent as `%2B`.
    #[param(format = DateTime)]
    pub from: String,
    /// The moment the period ends, excluded, after `from`.
    #[param(format = DateTime)]
    pub to: String,
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new().routes(routes!(usage_handler))
}

fn total_body(total: Total) -> UsageTotalBody {
    UsageTotalBody {
        meter: total.kind.meter().as_str().to_owned(),
        kind: total.kind.as_str().to_owned(),
        quantity: total.quantity,
        people: total
            .people
            .into_iter()
            .map(|(person, quantity)| PersonUsageBody {
                person_id: person.map(|person| person.to_string()),
                quantity,
            })
            .collect(),
    }
}

/// Reads the project's usage in a period, per meter and kind and per person who asked.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/usage",
    operation_id = "readUsage",
    security(("operator" = [])),
    params(("project_id" = String, Path, format = "uuid"), UsageQuery),
    responses(
        (status = 200, description = "The project's usage in the period.", body = ProjectUsageBody),
        (status = 400, description = "`from` or `to` is missing or not an RFC 3339 date and time, or `from` is not before `to`.", body = PlatformError),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 404, description = "No such project of this operator.", body = PlatformError),
    ),
)]
async fn usage_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path(project): Path<String>,
    query: Result<Query<UsageQuery>, QueryRejection>,
) -> Response {
    let project = match operated_project(&platform, &headers, &project).await {
        Ok(project) => project,
        Err(refused) => return refused,
    };
    let period = query
        .ok()
        .and_then(|Query(query)| Period::parse(&query.from, &query.to));
    let Some(period) = period else {
        return platform_error(
            StatusCode::BAD_REQUEST,
            "`from` and `to` must be RFC 3339 dates and times, `from` before `to`",
        );
    };
    match usage_in(&platform.metering, &project, &period).await {
        Ok(totals) => Json(ProjectUsageBody {
            from: period.from.as_str().to_owned(),
            to: period.to.as_str().to_owned(),
            totals: totals.into_iter().map(total_body).collect(),
        })
        .into_response(),
        Err(_) => internal(),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::{PersonUsageBody, ProjectUsageBody, UsageTotalBody};

    const OPERATION: &str = "external/operation.openapi.json";

    #[test]
    fn its_bodies_match_the_operation_contract() {
        round_trips::<PersonUsageBody>(OPERATION, "PersonUsage");
        round_trips::<UsageTotalBody>(OPERATION, "UsageTotal");
        round_trips::<ProjectUsageBody>(OPERATION, "ProjectUsage");
    }
}
