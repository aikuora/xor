//! egress's documents are the committed contracts, and every answer its served routes give is one
//! they declare. A fake on 127.0.0.1 plays `conductor`, `vault` and the notes connector, and keeps
//! each call's outcome `conductor` was told; the attacks on a run's call are in `call_attacks`, the
//! OIDC routes' fakes, a provider and `vault`, are in `outbound`, and their attacks in `attacks`.

mod attacks;
mod call_attacks;
mod model_attacks;
mod model_calls;
mod outbound;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use schema::{Operation, Served, committed};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::api::Caller;
use crate::call_api;
use crate::calls::{ConductorRecorder, Connectors, EgressPorts, Ports, VaultCredentials};
use crate::testing::{claims, signed_call};

use super::{calls, outbound};

const SIGNED_REQUEST: &str = "internal/signed-request.openapi.json";
const OUTBOUND: &str = "internal/outbound.openapi.json";

const SEND_CALL: Operation = Operation {
    contract: SIGNED_REQUEST,
    method: "POST",
    path: "/v1/calls",
};

/// Nothing listens there.
const NOWHERE: &str = "http://127.0.0.1:1";

#[test]
fn its_documents_are_committed() {
    let document = calls().into_openapi().to_pretty_json().unwrap();
    committed(SIGNED_REQUEST, &document).unwrap();
    let document = outbound().into_openapi().to_pretty_json().unwrap();
    committed(OUTBOUND, &document).unwrap();
}

/// The service key egress sends `vault`.
const VAULT_KEY: &str = "egress-key";
/// The key of egress's pair with `conductor`, which egress sends it.
pub const RECORD_KEY: &str = "record-key";
/// The key of `conductor`'s pair with egress, which only the outbound requests take.
pub const OUTBOUND_KEY: &str = "outbound-key";

/// `conductor` as egress knows it, apart from the keys of egress's own pairs.
pub fn caller() -> Caller {
    Caller::new(OUTBOUND_KEY, &[RECORD_KEY, VAULT_KEY]).unwrap()
}

/// Whether `headers` carry egress's key to `conductor`, which `conductor`'s record takes.
pub fn from_egress(headers: &HeaderMap) -> bool {
    let bearer = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    bearer == Some(&format!("Bearer {RECORD_KEY}"))
}

/// `vault` gives the key only to egress's service key, for a connector's call.
async fn credential(headers: HeaderMap, Json(asked): Json<Value>) -> (StatusCode, Json<Value>) {
    let bearer = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    if bearer != Some(&format!("Bearer {VAULT_KEY}")) {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "no key"})));
    }
    let named = claims(&asked["request"]);
    let only_its_request = asked.as_object().is_some_and(|asked| asked.len() == 1);
    if !only_its_request || named["purpose"] != "connector" || named["connector"] != "notes" {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "not a call"})),
        );
    }
    (StatusCode::OK, Json(json!({"secret": "a-key"})))
}

/// `conductor` records the third call of a run, only from egress, refusing any other, as its
/// record does a sequence that is not the run's next, and answers it as recorded: its request's
/// method and path, and its body's facts in canonical form.
async fn record(headers: HeaderMap, Json(call): Json<Value>) -> (StatusCode, Json<Value>) {
    if !from_egress(&headers) {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "no key"})));
    }
    let named = claims(&call["request"]);
    if named["sequence"] == 3 {
        let facts = protocol::canonical(call["body"].as_str().unwrap(), None).unwrap();
        let recorded = json!({"method": named["method"], "path": named["path"], "facts": facts});
        (
            StatusCode::CREATED,
            Json(json!({"entry_id": 1, "call": recorded})),
        )
    } else {
        (
            StatusCode::CONFLICT,
            Json(json!({"error": "refused: out_of_sequence"})),
        )
    }
}

/// Each outcome `conductor` was told, with the entry it names.
type Outcomes = Arc<Mutex<Vec<(i64, Value)>>>;

/// `conductor` takes the outcome of a call it recorded.
async fn outcome(
    State(outcomes): State<Outcomes>,
    Path(entry): Path<i64>,
    Json(outcome): Json<Value>,
) -> (StatusCode, Json<Value>) {
    outcomes.lock().unwrap().push((entry, outcome));
    (StatusCode::CREATED, Json(json!({"entry_id": entry + 1})))
}

/// `conductor` records and takes outcomes, `vault` gives a key and the notes API creates a note,
/// all at one base URL: it, and the outcomes `conductor` took.
async fn fake() -> (String, Outcomes) {
    let outcomes = Outcomes::default();
    let routes = Router::new()
        .route("/internal/v1/records", post(record))
        .route("/internal/v1/records/{entry}/outcome", post(outcome))
        .route("/v1/credentials", post(credential))
        .route(
            "/notes",
            post(|| async { (StatusCode::CREATED, "{\"id\":1}") }),
        )
        .with_state(Arc::clone(&outcomes));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    (base, outcomes)
}

/// A client of the in-process fake at `base`, on the loopback.
pub fn local(base: &str) -> link::Link {
    link::Link::new(base).unwrap()
}

fn ports(conductor: &str, others: &str) -> EgressPorts {
    let connectors = BTreeMap::from([("notes".to_owned(), others.to_owned())]);
    Ports {
        requests: crate::testing::checkers(),
        recorder: ConductorRecorder::new(local(conductor).with_key(RECORD_KEY)),
        credentials: VaultCredentials::new(local(others), VAULT_KEY),
        external: Connectors::new(&connectors).unwrap(),
    }
}

/// The third call of a run, to the notes API, its request written as its claims.
fn notes_named() -> Value {
    json!({
        "request": {
            "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
            "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
            "step_id": "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b",
            "sequence": 3,
            "connector": "notes",
            "endpoint": "create",
            "method": "POST",
            "path": "/notes"
        },
        "body": "{\"text\":\"hello\"}"
    })
}

/// The third call of a run, to the notes API, with the request `conductor` signed for it.
fn notes_call() -> Value {
    signed_call(&notes_named())
}

/// A recorded call is answered once `conductor` took its answer, with the credential struck, as
/// the call's outcome for the project its request names.
#[tokio::test]
async fn a_recorded_call_is_answered_as_declared_once_conductor_took_its_outcome() {
    let (base, outcomes) = fake().await;
    let egress = Served::start(call_api(ports(&base, &base))).await.unwrap();
    let answer = egress
        .call(&SEND_CALL, &[], Some(&notes_call()))
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
    assert_eq!(
        *outcomes.lock().unwrap(),
        [(
            1,
            json!({"project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
            "connector_call": {"answered": {"status": 201, "body": "{\"id\":1}"}}})
        )]
    );
}

/// A recorded call the notes API never answers is reported uncertain, so its run never sends it
/// again, and fails.
#[tokio::test]
async fn a_recorded_call_that_reaches_nothing_is_reported_uncertain() {
    let (base, outcomes) = fake().await;
    let unreached = BTreeMap::from([("notes".to_owned(), NOWHERE.to_owned())]);
    let ports = Ports {
        external: Connectors::new(&unreached).unwrap(),
        ..ports(&base, &base)
    };
    let egress = Served::start(call_api(ports)).await.unwrap();
    let answer = egress
        .call(&SEND_CALL, &[], Some(&notes_call()))
        .await
        .unwrap();
    assert_eq!(answer.status, 502);
    assert_eq!(
        *outcomes.lock().unwrap(),
        [(
            1,
            json!({"project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
            "connector_call": {"uncertain": {}}})
        )]
    );
}

#[tokio::test]
async fn a_call_is_recorded_with_its_requests_sequence() {
    let (base, _) = fake().await;
    let egress = Served::start(call_api(ports(&base, &base))).await.unwrap();
    let mut call = notes_named();
    call["request"]["sequence"] = 2.into();
    let answer = egress
        .call(&SEND_CALL, &[], Some(&signed_call(&call)))
        .await
        .unwrap();
    assert_eq!(answer.status, 502);
}

#[tokio::test]
async fn an_unrecorded_call_is_refused_as_declared() {
    let (base, _) = fake().await;
    let egress = Served::start(call_api(ports(NOWHERE, &base)))
        .await
        .unwrap();
    let answer = egress
        .call(&SEND_CALL, &[], Some(&notes_call()))
        .await
        .unwrap();
    assert_eq!(answer.status, 502);
}

/// A call with the longest body the call route lets out, of `\`, which JSON writes in two bytes
/// and the call in four, is read beside its request, and leaves.
#[tokio::test]
async fn a_call_with_the_longest_body_escaped_its_longest_is_read_and_sent() {
    let (base, _) = fake().await;
    let egress = Served::start(call_api(ports(&base, &base))).await.unwrap();
    let pairs = (protocol::CALL_BODY_MAX_BYTES - r#"{"text":"a"}"#.len()) / 2;
    let longest = format!(r#"{{"text":"a{}"}}"#, r"\\".repeat(pairs));
    assert_eq!(longest.len(), protocol::CALL_BODY_MAX_BYTES);
    let mut call = notes_named();
    call["body"] = longest.into();
    let answer = egress
        .call(&SEND_CALL, &[], Some(&signed_call(&call)))
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
}

/// A call over its limit is refused as declared, with nothing recorded or sent.
#[tokio::test]
async fn a_call_over_its_limit_is_refused_as_declared() {
    let (base, outcomes) = fake().await;
    let egress = Served::start(call_api(ports(&base, &base))).await.unwrap();
    let mut call = notes_call();
    call["body"] = "a".repeat(protocol::CALL_MAX_BYTES).into();
    let answer = egress.call(&SEND_CALL, &[], Some(&call)).await.unwrap();
    assert_eq!(answer.status, 413);
    assert_eq!(*outcomes.lock().unwrap(), []);
}

/// Signed requests at egress: a call whose request is not one `conductor` signed for a connector
/// call, with a key egress knows, within its time, is refused as declared, with nothing recorded,
/// opened or sent.
#[tokio::test]
async fn a_call_without_a_valid_signed_request_is_refused_as_declared() {
    let (base, outcomes) = fake().await;
    let egress = Served::start(call_api(ports(&base, &base))).await.unwrap();
    let signed = notes_call();
    let forged = protocol::RequestKeys::read(&protocol::testing::key_line().unwrap()).unwrap();
    let mut claims_of = claims(&signed["request"]);
    let forged = forged
        .sign(&serde_json::from_value(claims_of.clone()).unwrap())
        .unwrap();
    claims_of["iat"] = json!(protocol::unix_now() - 300);
    claims_of["exp"] = json!(protocol::unix_now() - 180);
    let expired = crate::testing::keys()
        .sign(&serde_json::from_value(claims_of).unwrap())
        .unwrap();
    for request in [
        json!(protocol::SIGNED_REQUEST_EXAMPLE),
        json!(forged),
        json!(expired),
        json!(crate::testing::oidc_request(
            "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
            "https://accounts.acme.example"
        )),
    ] {
        let mut call = signed.clone();
        call["request"] = request;
        let answer = egress.call(&SEND_CALL, &[], Some(&call)).await.unwrap();
        assert_eq!(answer.status, 403, "{call}");
    }
    let mut unsigned = notes_named();
    unsigned["request"] = json!("");
    let answer = egress.call(&SEND_CALL, &[], Some(&unsigned)).await;
    assert_eq!(answer.unwrap().status, 403);
    assert_eq!(*outcomes.lock().unwrap(), []);
}
