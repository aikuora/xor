//! The work API's routes for builds, which `sandbox` uses: which projects have work, a project's
//! next build, the component it built, how it ended, and a version's component for its runs.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use protocol::{
    BuildResult, COMPONENT_MAX_BYTES, COMPONENT_MEDIA_TYPE, MANIFEST_MAX_BYTES, ProjectsWithWork,
    REFUSAL_MAX_CHARS, is_sha256,
};
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;

use crate::http::{error, internal};
use crate::ids::{ProjectId, VersionId};
use crate::platform::Platform;

use super::super::application::{
    Built, FinishError, finish_build, keep_component, next_build, projects_with_work,
    version_component,
};

/// The largest build result read: room for a manifest of the largest size, escaped as JSON text.
const RESULT_LIMIT_BYTES: usize = MANIFEST_MAX_BYTES * 2 + 4096;
const NOT_BUILDING: &str = "no such version is building";

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(projects_handler))
        .routes(routes!(next_handler))
        .routes(routes!(finish_handler))
        .layer(DefaultBodyLimit::max(RESULT_LIMIT_BYTES))
        .routes(routes!(keep_component_handler).layer(DefaultBodyLimit::max(COMPONENT_MAX_BYTES)))
        .routes(routes!(component_handler))
}

/// The projects with a queued run or a building version, so `sandbox` starts a process for each.
#[utoipa::path(
    get,
    path = "/internal/v1/work/projects",
    operation_id = "projectsWithWork",
    security(("sandbox" = [])),
    responses(
        (status = 200, description = "Their ids; none when nothing waits.", body = ProjectsWithWork),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `egress`'s, or a project's own key, which is any key of a project key's form.", body = protocol::Error),
    ),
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
    security(("project" = [])),
    responses(
        (status = 200, description = "The version and its bundle.", body = protocol::Build),
        (status = 204, description = "No version is building."),
        (status = 404, description = "The project id is malformed.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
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

/// How a version's build ended: the manifest `sandbox` read twice alike, with the SHA-256 of the
/// component it sent, which conductor then reads into the project format, or why the build refused
/// the version. A manifest makes the version active, in the same transaction, only if the component
/// kept for it has that SHA-256; otherwise the version still builds and is handed out again.
#[utoipa::path(
    post,
    path = "/internal/v1/projects/{project_id}/builds/{version_id}",
    operation_id = "finishBuild",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("version_id" = String, Path, format = "uuid"),
    ),
    request_body = BuildResult,
    security(("project" = [])),
    responses(
        (status = 204, description = "Kept."),
        (status = 400, description = "Not exactly one of a manifest with its component's SHA-256 and a refusal, or one over its limit.", body = protocol::Error),
        (status = 409, description = "No such version is building, or the component kept for it does not have the SHA-256 the result names.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn finish_handler(
    State(platform): State<Platform>,
    Path((project, version)): Path<(String, String)>,
    Json(body): Json<BuildResult>,
) -> Response {
    let Some(reported) = reported(body) else {
        return error(StatusCode::BAD_REQUEST, "invalid build result");
    };
    let Some((project, version)) = ids(&project, &version) else {
        return error(StatusCode::CONFLICT, NOT_BUILDING);
    };
    let stores = (&platform.deploys, &platform.governance, &platform.record);
    match finish_build(stores, &project, &version, reported).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(FinishError::NotBuilding) => error(StatusCode::CONFLICT, NOT_BUILDING),
        Err(FinishError::OtherComponent) => error(
            StatusCode::CONFLICT,
            "the component kept for the version is not the one the result names",
        ),
        Err(FinishError::Store(_)) => internal(),
    }
}

/// The project and version a path names, when both are ids.
fn ids(project: &str, version: &str) -> Option<(ProjectId, VersionId)> {
    Some((
        ProjectId::parse(project).ok()?,
        VersionId::parse(version).ok()?,
    ))
}

/// A build result as the use case takes it: a manifest within its limit with its component's
/// SHA-256, or a refusal within its own; `None` for anything else.
fn reported(body: BuildResult) -> Option<Result<Built, String>> {
    match (body.manifest, body.component_sha256, body.refusal) {
        (Some(manifest), Some(component_sha256), None)
            if manifest.len() <= MANIFEST_MAX_BYTES && is_sha256(&component_sha256) =>
        {
            Some(Ok(Built {
                manifest,
                component_sha256,
            }))
        }
        (None, None, Some(refusal)) if refusal.chars().count() <= REFUSAL_MAX_CHARS => {
            Some(Err(refusal))
        }
        _ => None,
    }
}

/// The component a version's build compiled, sent before its result: stored, or replacing the one
/// sent before, only while the version builds, so no component replaces an active version's.
#[utoipa::path(
    put,
    path = "/internal/v1/projects/{project_id}/builds/{version_id}/component",
    operation_id = "keepComponent",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("version_id" = String, Path, format = "uuid"),
    ),
    request_body(content(("application/wasm")), description = "The component's bytes, at most 64 MiB."),
    security(("project" = [])),
    responses(
        (status = 204, description = "Kept for the version."),
        (status = 400, description = "The component's bytes could not be read whole, as when the connection dropped while they were sent; nothing is kept.", body = protocol::Error),
        (status = 409, description = "No such version is building.", body = protocol::Error),
        (status = 413, description = "The component is larger than 64 MiB.", body = protocol::Error),
        (status = 415, description = "The body is not `application/wasm`.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn keep_component_handler(
    State(platform): State<Platform>,
    Path((project, version)): Path<(String, String)>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let media = headers.get(header::CONTENT_TYPE).map(HeaderValue::as_bytes);
    if media != Some(COMPONENT_MEDIA_TYPE.as_bytes()) {
        return error(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "a component is application/wasm",
        );
    }
    let component = match body {
        Ok(component) => component,
        Err(rejection) if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            return error(
                StatusCode::PAYLOAD_TOO_LARGE,
                "the component is larger than 64 MiB",
            );
        }
        Err(_) => {
            return error(
                StatusCode::BAD_REQUEST,
                "the component could not be read whole",
            );
        }
    };
    let Some((project, version)) = ids(&project, &version) else {
        return error(StatusCode::CONFLICT, NOT_BUILDING);
    };
    match keep_component(&platform.deploys, &project, &version, &component).await {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(FinishError::NotBuilding | FinishError::OtherComponent) => {
            error(StatusCode::CONFLICT, NOT_BUILDING)
        }
        Err(FinishError::Store(_)) => internal(),
    }
}

/// The component an active version's build kept, which each run of that version loads its tool
/// from, once its SHA-256 is the one the run's work names.
#[utoipa::path(
    get,
    path = "/internal/v1/projects/{project_id}/versions/{version_id}/component",
    operation_id = "versionComponent",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("version_id" = String, Path, format = "uuid"),
    ),
    security(("project" = [])),
    responses(
        (status = 200, description = "The component's bytes.", content(("application/wasm"))),
        (status = 404, description = "No active version keeps a component by that id.", body = protocol::Error),
        (status = 401, description = "No key, or one that is no caller's and not of a project key's form.", body = protocol::Error),
        (status = 403, description = "Another caller's key: `sandbox`'s, `egress`'s, or another project's own key, which is any key of a project key's form but this project's.", body = protocol::Error),
    ),
)]
async fn component_handler(
    State(platform): State<Platform>,
    Path((project, version)): Path<(String, String)>,
) -> Response {
    let none = || {
        error(
            StatusCode::NOT_FOUND,
            "no active version keeps such a component",
        )
    };
    let Some((project, version)) = ids(&project, &version) else {
        return none();
    };
    match version_component(&platform.deploys, &project, &version).await {
        Ok(Some(component)) => {
            ([(header::CONTENT_TYPE, COMPONENT_MEDIA_TYPE)], component).into_response()
        }
        Ok(None) => none(),
        Err(_) => internal(),
    }
}
