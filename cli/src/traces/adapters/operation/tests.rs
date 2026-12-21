//! The adapter against a stand-in platform that answers as the operation API's examples do.

use axum::Router;
use axum::extract::{Path, RawQuery};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::get;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::super::super::domain::{TraceStep, TurnTrace};
use super::*;
use crate::session::{Address, Credential};

const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const SESSION: &str = "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f";
const OPERATION: &str = include_str!("../../../../../contracts/external/operation.openapi.json");

/// The first example of a schema in the operation API.
fn example(schema: &str) -> Value {
    let document: Value = serde_json::from_str(OPERATION).unwrap();
    document["components"]["schemas"][schema]["examples"][0].clone()
}

fn operator(headers: &HeaderMap) -> bool {
    headers
        .get("authorization")
        .is_some_and(|value| value == "Bearer operator-secret")
}

fn refused() -> (StatusCode, axum::Json<Value>) {
    (
        StatusCode::UNAUTHORIZED,
        axum::Json(json!({"error": "no operator"})),
    )
}

async fn stand_in() -> String {
    let platform = Router::new()
        .route(
            "/v1/projects/{project}/sessions",
            get(|headers: HeaderMap, RawQuery(query): RawQuery| async move {
                if !operator(&headers) {
                    return refused();
                }
                let mut sessions = example("Sessions");
                sessions["sessions"][0]["agent"] = json!(query.unwrap_or_default());
                (StatusCode::OK, axum::Json(sessions))
            }),
        )
        .route(
            "/v1/projects/{project}/sessions/{session}/trace",
            get(
                |headers: HeaderMap, Path((_, session)): Path<(String, String)>| async move {
                    if !operator(&headers) {
                        return refused();
                    }
                    if session != SESSION {
                        let missing = json!({"error": "no such session"});
                        return (StatusCode::NOT_FOUND, axum::Json(missing));
                    }
                    (StatusCode::OK, axum::Json(example("SessionTrace")))
                },
            ),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, platform).await });
    address
}

fn session(address: &str, credential: &str) -> Session {
    Session {
        address: Address::parse(address).unwrap(),
        credential: Credential::parse(credential).unwrap(),
    }
}

#[tokio::test]
async fn the_sessions_and_a_trace_read_what_the_contract_answers() {
    let address = stand_in().await;
    let api = OperationApi::new(Link::new(&address).unwrap());
    let operator = session(&address, "operator-secret");
    let listed = api.sessions(&operator, PROJECT, Some(5)).await.unwrap();
    assert_eq!(listed.sessions[0].id, SESSION);
    assert_eq!(listed.sessions[0].agent, "limit=5");
    let default = api.sessions(&operator, PROJECT, None).await.unwrap();
    assert_eq!(default.sessions[0].agent, "");
    let id = SessionId::parse(SESSION).unwrap();
    let trace = api.trace(&operator, PROJECT, &id).await.unwrap();
    assert_eq!(trace.session.id, SESSION);
    assert_eq!(trace.turns[0].steps[0].tool.as_deref(), Some("add_note"));
}

#[tokio::test]
async fn a_refusal_is_the_platforms_own_words() {
    let address = stand_in().await;
    let api = OperationApi::new(Link::new(&address).unwrap());
    let stranger = session(&address, "stranger");
    let refused = api.sessions(&stranger, PROJECT, None).await.unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the platform refused the credential (401): no operator"
    );
    let operator = session(&address, "operator-secret");
    let other = SessionId::parse("7b1e3c5a-2d4f-4e6a-9b8c-0d1e2f3a4b5c").unwrap();
    let missing = api.trace(&operator, PROJECT, &other).await.unwrap_err();
    assert_eq!(
        missing.to_string(),
        "the platform refused (404): no such session"
    );
}

/// Whether every example of the operation API's schema `name` reads as `T`.
fn every_example_reads<T: DeserializeOwned>(name: &str) {
    let document: Value = serde_json::from_str(OPERATION).unwrap();
    let examples = document["components"]["schemas"][name]["examples"].clone();
    for each in examples.as_array().unwrap() {
        assert!(
            serde_json::from_value::<T>(each.clone()).is_ok(),
            "{name}: {each}"
        );
    }
}

#[test]
fn every_example_of_the_session_routes_reads_as_its_type() {
    every_example_reads::<Sessions>("Sessions");
    every_example_reads::<SessionTrace>("SessionTrace");
    every_example_reads::<TurnTrace>("TurnTrace");
    every_example_reads::<TraceStep>("TraceStep");
}
