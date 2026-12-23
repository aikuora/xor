//! A build's report as a fake `conductor` receives it, each request with the project's own key: a
//! kept version's component, then its result naming that component's SHA-256; a refusal alone;
//! and, when the component is not taken, no result, so the version still builds and is handed out
//! again.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, Method, StatusCode, Uri, header};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::*;
use crate::digest::sha256;

const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const VERSION: &str = "7d1e0c52-3f9a-4b6e-9a0d-1c2b3d4e5f60";
/// The project's own key to `conductor`, which the fake takes alone.
const KEY: &str = "the-projects-own-key";
const BUILD: &str = "/internal/v1/projects/0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01/builds/7d1e0c52-3f9a-4b6e-9a0d-1c2b3d4e5f60";

/// One request the fake `conductor` received: its method, path, media type and body.
type Received = (Method, String, String, Vec<u8>);

#[derive(Clone)]
struct Fake {
    received: Arc<Mutex<Vec<Received>>>,
    /// What it answers a component with; every result is stored.
    component: StatusCode,
}

async fn received(
    State(fake): State<Fake>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> StatusCode {
    let bearer = headers.get(header::AUTHORIZATION);
    if bearer.and_then(|value| value.to_str().ok()) != Some(&format!("Bearer {KEY}")) {
        return StatusCode::UNAUTHORIZED;
    }
    let media = headers
        .get(header::CONTENT_TYPE)
        .map_or("", |value| value.to_str().unwrap())
        .to_owned();
    let answer = if method == Method::PUT {
        fake.component
    } else {
        StatusCode::NO_CONTENT
    };
    let request = (method, uri.path().to_owned(), media, body.to_vec());
    fake.received.lock().unwrap().push(request);
    answer
}

/// The builds of a fake `conductor` that answers a component with `component`, and what it
/// received.
async fn builds(component: StatusCode) -> (ConductorBuilds, Arc<Mutex<Vec<Received>>>) {
    let fake = Fake {
        received: Arc::default(),
        component,
    };
    let seen = Arc::clone(&fake.received);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().fallback(received).with_state(fake);
    tokio::spawn(async move { axum::serve(listener, app).await });
    let builds = ConductorBuilds::new(
        link::Link::new(&format!("http://{address}"))
            .unwrap()
            .with_key(KEY),
        PROJECT,
    );
    (builds, seen)
}

fn json(body: &[u8]) -> Value {
    serde_json::from_slice(body).unwrap()
}

#[tokio::test]
async fn a_kept_build_sends_its_component_then_its_result_naming_its_sha256() {
    let (builds, seen) = builds(StatusCode::NO_CONTENT).await;
    let component = b"\0asm the compiled bundle".to_vec();
    let kept = Outcome::Manifest {
        manifest: "{\"format\":1}".to_owned(),
        component: component.clone(),
    };
    builds.report(VERSION, kept).await.unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2, "{seen:?}");
    let (method, path, media, body) = &seen[0];
    assert_eq!(
        (method, path.as_str(), media.as_str(), body),
        (
            &Method::PUT,
            &*format!("{BUILD}/component"),
            "application/wasm",
            &component
        )
    );
    let (method, path, media, body) = &seen[1];
    assert_eq!(
        (method, path.as_str(), media.as_str()),
        (&Method::POST, BUILD, "application/json")
    );
    assert_eq!(
        json(body),
        json!({"manifest": "{\"format\":1}", "component_sha256": sha256(&component)})
    );
}

#[tokio::test]
async fn a_build_whose_component_is_not_taken_reports_no_result() {
    let (builds, seen) = builds(StatusCode::CONFLICT).await;
    let kept = Outcome::Manifest {
        manifest: "{\"format\":1}".to_owned(),
        component: b"\0asm".to_vec(),
    };
    let reported = builds.report(VERSION, kept).await;
    assert_eq!(
        reported,
        Err(PortError(
            "conductor answered 409 to the component".to_owned()
        ))
    );
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0].0, Method::PUT);
}

#[tokio::test]
async fn a_refused_build_reports_its_reason_and_sends_no_component() {
    let (builds, seen) = builds(StatusCode::NO_CONTENT).await;
    let refused = Outcome::Refused("the manifest answered differently on a second read".to_owned());
    builds.report(VERSION, refused).await.unwrap();
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!((&seen[0].0, seen[0].1.as_str()), (&Method::POST, BUILD));
    assert_eq!(
        json(&seen[0].3),
        json!({"refusal": "the manifest answered differently on a second read"})
    );
}
