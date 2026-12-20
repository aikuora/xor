//! The work API's routes for builds, which `sandbox` uses: which projects have work, a project's
//! next build, and how it ended.

use axum::Json;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use protocol::{BuildResult, MANIFEST_MAX_BYTES, ProjectsWithWork, REFUSAL_MAX_CHARS};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{error, internal};
use crate::ids::{ProjectId, VersionId};
use crate::platform::Platform;

use super::super::application::{FinishError, finish_build, next_build, projects_with_work};

/// The largest build result read: room for a manifest of the largest size, escaped as JSON text.
const RESULT_LIMIT_BYTES: usize = MANIFEST_MAX_BYTES * 2 + 4096;

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(projects_handler))
        .routes(routes!(next_handler))
        .routes(routes!(finish_handler))
        .layer(DefaultBodyLimit::max(RESULT_LIMIT_BYTES))
}

/// The projects with a queued run or a building version, so `sandbox` starts a process for each.
#[utoipa::path(
    get,
    path = "/internal/v1/work/projects",
    operation_id = "projectsWithWork",
    responses((status = 200, description = "Their ids; none when nothing waits.", body = ProjectsWithWork)),
)]
async fn projects_handler(State(platform): State<Platform>) -> Response {
    match projects_with_work(&platform.deploys).await {
        Ok(projects) => Json(ProjectsWithWork {
            projects: projects.iter().map(ToString::to_string).collect(),
        })
        .into_response(),
        Err(_) => internal(),
    }
}

/// The project's oldest version still building. Asking changes nothing, so a build whose process
/// stopped before answering is handed out again.
#[utoipa::path(
    get,
    path = "/internal/v1/projects/{project_id}/builds/next",
    operation_id = "nextBuild",
    params(("project_id" = String, Path, format = "uuid")),
    responses(
        (status = 200, description = "The version and its bundle.", body = protocol::Build),
        (status = 204, description = "No version is building."),
        (status = 404, description = "The project id is malformed.", body = protocol::Error),
    ),
)]
async fn next_handler(State(platform): State<Platform>, Path(project): Path<String>) -> Response {
    let Ok(project) = ProjectId::parse(&project) else {
        return error(StatusCode::NOT_FOUND, "no such project");
    };
    match next_build(&platform.deploys, &project).await {
        Ok(Some(build)) => Json(protocol::Build {
            version_id: build.version.to_string(),
            bundle: build.bundle,
        })
        .into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(_) => internal(),
    }
}

/// How a version's build ended: the manifest `sandbox` read twice alike, which conductor then reads
/// into the project format, or why the build refused the version.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/builds/{version_id}",
    operation_id = "finishBuild",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("version_id" = String, Path, format = "uuid"),
    ),
    request_body = BuildResult,
    responses(
        (status = 204, description = "Kept."),
        (status = 400, description = "Not exactly one of a manifest and a refusal, or one over its limit.", body = protocol::Error),
        (status = 409, description = "No such version is building.", body = protocol::Error),
    ),
)]
async fn finish_handler(
    State(platform): State<Platform>,
    Path((project, version)): Path<(String, String)>,
    Json(body): Json<BuildResult>,
) -> Response {
    let reported = match (body.manifest, body.refusal) {
        (Some(manifest), None) if manifest.len() <= MANIFEST_MAX_BYTES => Ok(manifest),
        (None, Some(refusal)) if refusal.chars().count() <= REFUSAL_MAX_CHARS => Err(refusal),
        _ => return error(StatusCode::BAD_REQUEST, "invalid build result"),
    };
    let (Ok(project), Ok(version)) = (ProjectId::parse(&project), VersionId::parse(&version))
    else {
        return error(StatusCode::CONFLICT, "no such version is building");
    };
    let approvals = &platform.governance;
    match finish_build(&platform.deploys, approvals, &project, &version, reported).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(FinishError::NotBuilding) => error(StatusCode::CONFLICT, "no such version is building"),
        Err(FinishError::Store(_)) => internal(),
    }
}
