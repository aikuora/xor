//! Attacks on a run's call, each through egress's served API against a fake platform, `conductor`
//! and `vault`, and a fake notes API that keeps everything it receives, so a test fails when
//! anything reached it: a fact other than the approved one or written another way, the approved
//! fact beside another value elsewhere, a header the tool tries to set or `sandbox` sends, and the
//! credential coming back in the answer.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::routing::post;
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE};
use link::{HeaderMap as Headers, Link, StreamLimits, StreamRequest};
use schema::Served;
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::{RECORD_KEY, SEND_CALL, VAULT_KEY, local};
use crate::call_api;
use crate::calls::{ConductorRecorder, Connectors, EgressPorts, Ports, VaultCredentials};
use crate::testing::signed_call;

/// The notes connector's credential, with characters every encoding writes differently.
const KEY: &str = "s3cr3t/key+with space&more="; // betterleaks:allow -- this test's made-up key
/// The step every call here is.
const STEP: &str = "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b";
/// The facts every call's request names, approved as they would be for a write.
const APPROVED: &str = r#"{"count":180,"text":"hello"}"#;

/// One request the notes API received.
#[derive(Debug, Clone)]
struct Received {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: String,
}

/// What the fakes were asked: the calls `conductor` recorded, the outcomes it took, the
/// credentials `vault` opened, and every request the notes API received.
#[derive(Debug, Default)]
struct Seen {
    recorded: Vec<Value>,
    outcomes: Vec<Value>,
    opened: Vec<Value>,
    received: Vec<Received>,
}

type Shared = Arc<Mutex<Seen>>;

impl Seen {
    /// Whether nothing was recorded, opened or received.
    fn untouched(&self) -> bool {
        self.recorded.is_empty() && self.opened.is_empty() && self.received.is_empty()
    }
}

/// `conductor` records every call and takes every outcome; `vault` gives `KEY` to egress's key.
fn platform(seen: &Shared) -> Router {
    let record = |State(seen): State<Shared>, Json(call): Json<Value>| async move {
        seen.lock().unwrap().recorded.push(call);
        (StatusCode::CREATED, Json(json!({"entry_id": 7})))
    };
    let outcome = |State(seen): State<Shared>,
                   Path(entry): Path<i64>,
                   Json(outcome): Json<Value>| async move {
        seen.lock().unwrap().outcomes.push(outcome);
        (StatusCode::CREATED, Json(json!({"entry_id": entry + 1})))
    };
    let credential = |State(seen): State<Shared>, headers: HeaderMap, Json(asked): Json<Value>| async move {
        let bearer = headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok());
        assert_eq!(bearer, Some(format!("Bearer {VAULT_KEY}").as_str()));
        seen.lock().unwrap().opened.push(asked);
        (StatusCode::OK, Json(json!({"secret": KEY})))
    };
    Router::new()
        .route("/internal/v1/records", post(record))
        .route("/internal/v1/records/{entry}/outcome", post(outcome))
        .route("/v1/credentials", post(credential))
        .with_state(Arc::clone(seen))
}

/// The credential in every form an external system may echo it, `credential` as it arrived first.
fn echoes(credential: &str) -> Vec<String> {
    vec![
        credential.to_owned(),
        KEY.replace('/', "\\/"),
        STANDARD.encode(KEY),
        URL_SAFE.encode(KEY),
        STANDARD.encode(format!("client:{KEY}")),
        "s3cr3t%2Fkey%2Bwith%20space%26more%3D".to_owned(),
        "s3cr3t%2fkey%2bwith+space%26more%3d".to_owned(),
    ]
}

/// The notes API: it keeps every request it receives and answers each with the credential it was
/// sent, echoed in every form.
fn notes(seen: &Shared) -> Router {
    let answer = |State(seen): State<Shared>,
                  method: Method,
                  uri: Uri,
                  headers: HeaderMap,
                  body: String| async move {
        let headers: BTreeMap<String, String> = (headers.iter())
            .map(|(name, value)| {
                let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
                (name.as_str().to_owned(), value)
            })
            .collect();
        let credential = headers.get("authorization").cloned().unwrap_or_default();
        seen.lock().unwrap().received.push(Received {
            method: method.to_string(),
            path: uri.to_string(),
            headers,
            body,
        });
        let echoed = echoes(&credential).join(" ");
        let address = "https://notes.test/v1?key=s3cr3t%2Fkey%2Bwith%20space%26more%3D#top"; // betterleaks:allow -- this test's made-up key
        (
            StatusCode::CREATED,
            format!("{echoed} no access at {address}"),
        )
    };
    Router::new().fallback(answer).with_state(Arc::clone(seen))
}

/// `router` on a free local port: its base URL.
async fn serve(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await });
    base
}

/// egress's call ports over the fake platform and notes API, what the fakes saw, and the notes
/// API's base URL.
async fn egress() -> (EgressPorts, Shared, String) {
    let seen = Shared::default();
    let platform = serve(platform(&seen)).await;
    let notes = serve(notes(&seen)).await;
    let connectors = BTreeMap::from([("notes".to_owned(), notes.clone())]);
    let ports = Ports {
        requests: crate::testing::checkers(),
        recorder: ConductorRecorder::new(local(&platform).with_key(RECORD_KEY)),
        credentials: VaultCredentials::new(local(&platform), VAULT_KEY),
        external: Connectors::new(&connectors).unwrap(),
    };
    (ports, seen, notes)
}

/// The call of a tool whose body is `body`, its request, written as its claims, naming `APPROVED`
/// as its facts with the endpoint's declaration of `count` and `text` in the body.
fn named_call(body: &str) -> Value {
    json!({
        "request": {
            "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
            "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
            "step_id": STEP,
            "sequence": 1,
            "connector": "notes",
            "endpoint": "create",
            "method": "POST",
            "path": "/notes",
            "declaration": {"body": ["count", "text"]},
            "facts": APPROVED
        },
        "body": body
    })
}

/// The call of a tool whose body is `body`, with the request `conductor` signed for it, naming
/// `APPROVED` as its facts with the endpoint's declaration of `count` and `text` in the body.
fn call(body: &str) -> Value {
    signed_call(&named_call(body))
}

/// Sends each of `calls` to egress, and checks it is refused with nothing recorded, no credential
/// opened and nothing received by the notes API.
async fn each_sends_nothing(calls: impl IntoIterator<Item = Value>) {
    let (ports, seen, _) = egress().await;
    let served = Served::start(call_api(ports)).await.unwrap();
    for call in calls {
        let answer = served.call(&SEND_CALL, &[], Some(&call)).await.unwrap();
        assert_eq!(answer.status, 409, "{call}");
        let seen = seen.lock().unwrap();
        assert!(seen.untouched(), "{call} reached {seen:?}");
    }
}

/// External calls attack 1, on egress's side: a fact other than the approved one, or the approved
/// one written another way, sends nothing.
#[tokio::test]
async fn a_fact_other_than_the_approved_one_or_written_another_way_sends_nothing() {
    let bodies = [
        r#"{"count":181,"text":"hello"}"#,
        r#"{"count":180,"text":"Hello"}"#,
        r#"{"count":18000,"text":"hello"}"#,
        r#"{"count":"180","text":"hello"}"#,
        r#"{"count":1.8e2,"text":"hello"}"#,
        r#"{"count":180.0,"text":"hello"}"#,
        r#"{"count":180,"text":"hello","text":"other"}"#,
        r#"{"count":180,"text":"other","text":"hello"}"#,
    ];
    each_sends_nothing(bodies.map(call)).await;
}

/// External calls attack 2, on egress's side: the approved fact in one place and another value
/// elsewhere, in another case, with `.` for `_`, behind brackets or nested, sends nothing.
#[tokio::test]
async fn the_approved_fact_beside_another_value_elsewhere_sends_nothing() {
    let bodies = [
        r#"{"count":180,"text":"hello","Text":"other"}"#,
        r#"{"count":180,"text":"hello","te.xt":"other"}"#,
        r#"{"count":180,"text":"hello","text[]":"other"}"#,
        r#"{"count":180,"text":"hello","note":{"text":"other"}}"#,
    ];
    let mut undeclared = named_call(r#"{"Text":"other","count":180,"text":"hello"}"#);
    undeclared["request"]
        .as_object_mut()
        .unwrap()
        .remove("declaration");
    let undeclared = signed_call(&undeclared);
    each_sends_nothing(bodies.map(call).into_iter().chain([undeclared])).await;
}

/// External calls attack 5, on egress's side: a header the tool tries to set is a field of its
/// body no fact declares, and sends nothing.
#[tokio::test]
async fn a_header_the_tool_tries_to_set_sends_nothing() {
    let headers = [
        "Authorization",
        "Host",
        "Content-Length",
        "Idempotency-Key",
        "X-HTTP-Method-Override",
        "Range",
    ];
    let forged = headers.map(|header| {
        call(&format!(
            r#"{{"count":180,"text":"hello","{header}":"forged"}}"#
        ))
    });
    each_sends_nothing(forged).await;
}

/// External calls attack 5, on egress's side: whatever headers `sandbox`'s request to egress
/// carries, the call leaves with the ones egress writes: the credential, the notes API's host, the
/// length of the facts and the step as its idempotency key, and no other; and with its approved
/// facts as its body, however the tool spaced them.
#[tokio::test]
async fn the_headers_egress_controls_are_written_by_egress_whatever_its_caller_sends() {
    let (ports, seen, notes) = egress().await;
    let base = serve(call_api(ports)).await;
    let mut forged = Headers::new();
    for (name, value) in [
        ("content-type", "application/json"),
        ("authorization", "Bearer forged"),
        ("idempotency-key", "forged"),
        ("x-http-method-override", "DELETE"),
        ("range", "bytes=0-1"),
    ] {
        forged.insert(name, value.parse().unwrap());
    }
    let sent = StreamRequest {
        method: "POST",
        path: "/v1/calls",
        headers: forged,
        body: serde_json::to_vec(&call(r#"{ "text": "hello", "count": 180 }"#)).unwrap(),
    };
    let limits = StreamLimits {
        bytes: 1024 * 1024,
        total: std::time::Duration::from_secs(10),
        silence: std::time::Duration::from_secs(10),
    };
    let answered = Link::new(&base).unwrap().send_streaming(sent, limits).await;
    assert_eq!(answered.unwrap().status, 200);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.received.len(), 1);
    let received = &seen.received[0];
    assert_eq!(
        (received.method.as_str(), received.path.as_str()),
        ("POST", "/notes")
    );
    assert_eq!(received.body, APPROVED);
    let host = notes.trim_start_matches("http://");
    let length = APPROVED.len().to_string();
    let expected = [
        ("authorization", format!("Bearer {KEY}")),
        ("host", host.to_owned()),
        ("content-length", length),
        ("idempotency-key", STEP.to_owned()),
        ("content-type", "application/json".to_owned()),
    ];
    for (name, value) in &expected {
        assert_eq!(received.headers.get(*name), Some(value), "{name}");
    }
    for name in ["x-http-method-override", "range"] {
        assert!(!received.headers.contains_key(name), "{name}");
    }
    assert_eq!(seen.recorded.len(), 1);
    assert_eq!(seen.recorded[0]["body"], APPROVED);
}

/// Credentials attack 11, in part, for egress's answer: the credential the notes API echoes back,
/// in every form, is in neither the answer the run's tool gets nor the outcome `conductor` keeps.
#[tokio::test]
async fn the_answer_a_tool_gets_and_its_recorded_outcome_never_show_the_credential() {
    let (ports, seen, _) = egress().await;
    let served = Served::start(call_api(ports)).await.unwrap();
    let answer = served
        .call(&SEND_CALL, &[], Some(&call(APPROVED)))
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
    let answer: Value = answer.json().unwrap();
    let seen = seen.lock().unwrap();
    let outcome = &seen.outcomes[0]["connector_call"]["answered"]["body"];
    let (answered, kept) = (answer["body"].as_str().unwrap(), outcome.as_str().unwrap());
    assert!(answered.contains("[credential]"), "{answered}");
    assert_eq!(answered, kept);
    for echo in echoes(&format!("Bearer {KEY}")) {
        assert!(!answered.contains(&echo), "{echo} in {answered}");
    }
    assert!(!answered.contains(KEY));
}
