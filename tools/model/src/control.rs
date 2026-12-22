//! The control port, in plain HTTP, where a test scripts the provider, releases what it holds and
//! reads what it was asked.

use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use serde::Deserialize;

use crate::script::{Models, Script};

/// The largest script it takes: room for an answer past the 16 MiB `egress` reads of one.
const MAX_SCRIPT: usize = 64 * 1024 * 1024;

/// The query that names a model.
#[derive(Deserialize)]
struct Named {
    model: Option<String>,
}

/// The routes of the control port over `models`.
pub fn router(models: Arc<Models>) -> Router {
    Router::new()
        .route("/ready", get(|| async { "ready" }))
        .route(
            "/script",
            post(script).layer(DefaultBodyLimit::max(MAX_SCRIPT)),
        )
        .route("/release", post(release))
        .route("/requests", get(requests))
        .with_state(models)
}

/// `POST /script`: `204` once the answers are queued, `422` naming what is wrong otherwise.
async fn script(State(models): State<Arc<Models>>, body: Bytes) -> Response {
    match serde_json::from_slice::<Script>(&body) {
        Ok(script) => {
            models.script(script);
            StatusCode::NO_CONTENT.into_response()
        }
        Err(error) => (StatusCode::UNPROCESSABLE_ENTITY, error.to_string()).into_response(),
    }
}

/// `POST /release?model=`: `204` when it released a held answer, `404` when none was held.
async fn release(State(models): State<Arc<Models>>, Query(named): Query<Named>) -> Response {
    let Some(model) = named.model else {
        return no_model();
    };
    if models.release(&model) {
        StatusCode::NO_CONTENT.into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

/// `GET /requests?model=`: what that model was asked, in order, `[]` for nothing.
async fn requests(State(models): State<Arc<Models>>, Query(named): Query<Named>) -> Response {
    match named.model {
        Some(model) => Json(models.received(&model)).into_response(),
        None => no_model(),
    }
}

fn no_model() -> Response {
    (StatusCode::BAD_REQUEST, "the query names no model").into_response()
}

#[cfg(test)]
mod tests {
    use link::{Link, Outgoing};

    use crate::start;

    /// The status and body `base` answers `method path` with `body`.
    async fn ask(base: &str, method: &str, path: &str, body: Option<&str>) -> (u16, String) {
        let outgoing = Outgoing {
            method,
            path,
            bearer: None,
            body: body.map(|body| body.as_bytes().to_vec()),
        };
        let answer = Link::new(base).unwrap().send(outgoing).await.unwrap();
        (answer.status, String::from_utf8(answer.body).unwrap())
    }

    #[tokio::test]
    async fn only_the_control_port_is_ready_and_a_script_with_an_unknown_member_is_refused() {
        let running = start().await.unwrap();
        let control = running.control.as_str();
        assert_eq!(
            ask(control, "GET", "/ready", None).await,
            (200, "ready".to_owned())
        );
        assert_eq!(ask(&running.provider, "GET", "/ready", None).await.0, 404);
        let unknown = r#"{"model": "m", "answers": [{"text": ["a"], "colour": "red"}]}"#;
        let (status, why) = ask(control, "POST", "/script", Some(unknown)).await;
        assert_eq!(status, 422);
        assert!(why.contains("colour"), "{why}");
        let script = r#"{"model": "m", "answers": [{"text": ["a"], "hold": true}]}"#;
        assert_eq!(ask(control, "POST", "/script", Some(script)).await.0, 204);
        let asked = ask(control, "GET", "/requests?model=m", None).await;
        assert_eq!(asked, (200, "[]".to_owned()));
        assert_eq!(ask(control, "GET", "/requests", None).await.0, 400);
        assert_eq!(ask(control, "POST", "/release?model=m", None).await.0, 404);
    }
}
