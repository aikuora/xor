//! The APIs conductor serves and the `OpenAPI` document of each, built from its routes' own
//! declarations, so a document cannot differ from the code that answers it.

use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

use crate::platform::Platform;
use crate::{governance, record, runs};

#[derive(OpenApi)]
#[openapi(info(
    title = "Platform API",
    version = "0.1.0",
    description = "What apps and people ask of a project: tool calls and their approvals."
))]
struct PlatformDocument;

#[derive(OpenApi)]
#[openapi(info(
    title = "Work",
    version = "0.2.0",
    description = "sandbox asks conductor for the next run of its project, and returns its result."
))]
struct WorkDocument;

#[derive(OpenApi)]
#[openapi(info(
    title = "Record before sending",
    version = "0.2.0",
    description = "conductor records a run's call before egress sends it; egress sends only after this answers 201."
))]
struct RecordDocument;

/// The platform API, for apps and people: `contracts/external/platform.openapi.json`.
pub fn platform() -> OpenApiRouter<Platform> {
    OpenApiRouter::with_openapi(PlatformDocument::openapi())
        .merge(governance::platform_router())
        .merge(runs::platform_router())
}

/// The work API, for `sandbox`: `contracts/internal/work.openapi.json`.
pub fn work() -> OpenApiRouter<Platform> {
    OpenApiRouter::with_openapi(WorkDocument::openapi()).merge(runs::internal_router())
}

/// The record-before-sending API, for `egress`: `contracts/internal/record.openapi.json`.
pub fn record() -> OpenApiRouter<Platform> {
    OpenApiRouter::with_openapi(RecordDocument::openapi()).merge(record::internal_router())
}

#[cfg(test)]
mod tests;
