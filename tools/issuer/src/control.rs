//! The control port, in plain HTTP, where a test says whom the issuer signs in: each person by
//! subject, with the projects their role claim names, and whether they are disabled.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use serde::Deserialize;

use crate::Issuer;

/// The longest subject it keeps, as OIDC bounds one (Core, section 2).
const SUBJECT_MAX_CHARS: usize = 255;
/// The most projects a claim names here: past the 256 `conductor` reads, so a test can see it
/// refuse a longer list.
const PROJECTS_MAX: usize = 1024;

/// A person, as a test sets them.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Set {
    projects: Vec<String>,
    #[serde(default)]
    disabled: bool,
}

/// The routes of the control port over `issuer`.
pub fn router(issuer: Arc<Issuer>) -> Router {
    Router::new()
        .route("/ready", get(|| async { "ready" }))
        .route("/people/{subject}", put(person))
        .with_state(issuer)
}

/// `PUT /people/{subject}`: `204` once set, `400` for a subject out of bounds, `422` naming what is
/// wrong with the body.
async fn person(
    State(issuer): State<Arc<Issuer>>,
    Path(subject): Path<String>,
    body: Bytes,
) -> Response {
    if !(1..=SUBJECT_MAX_CHARS).contains(&subject.chars().count()) {
        return (StatusCode::BAD_REQUEST, "a subject is 1 to 255 characters").into_response();
    }
    match serde_json::from_slice::<Set>(&body) {
        Ok(set) if set.projects.len() <= PROJECTS_MAX => {
            issuer.people.set(&subject, set.projects, set.disabled);
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(_) => (StatusCode::UNPROCESSABLE_ENTITY, "at most 1024 projects").into_response(),
        Err(error) => (StatusCode::UNPROCESSABLE_ENTITY, error.to_string()).into_response(),
    }
}
