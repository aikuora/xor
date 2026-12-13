//! egress's document is the committed contract, and every answer its served route gives is one it
//! declares. A fake on 127.0.0.1 plays `conductor`, `vault` and the notes connector.

use std::collections::BTreeMap;

use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use schema::{Operation, Served, committed};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::call_api;
use crate::calls::{ConductorRecorder, Connectors, EgressPorts, Ports, VaultCredentials};

use super::calls;

const SIGNED_REQUEST: &str = "internal/signed-request.openapi.json";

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
}

/// `conductor` records, `vault` gives a key and the notes API creates a note, all at one base URL.
async fn fake() -> String {
    let routes = Router::new()
        .route(
            "/internal/v1/records",
            post(|| async { (StatusCode::CREATED, Json(json!({"entry_id": 1}))) }),
        )
        .route(
            "/v1/credentials",
            post(|| async { Json(json!({"secret": "a-key"})) }),
        )
        .route(
            "/notes",
            post(|| async { (StatusCode::CREATED, "{\"id\":1}") }),
        );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    base
}

fn ports(conductor: &str, others: &str) -> EgressPorts {
    let connectors = BTreeMap::from([("notes".to_owned(), others.to_owned())]);
    Ports {
        recorder: ConductorRecorder::new(conductor).unwrap(),
        credentials: VaultCredentials::new(others).unwrap(),
        external: Connectors::new(&connectors).unwrap(),
    }
}

fn notes_call() -> Value {
    json!({
        "request": {
            "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
            "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
            "connector": "notes",
            "endpoint": "create",
            "method": "POST",
            "path": "/notes"
        },
        "body": "{\"text\":\"hello\"}"
    })
}

#[tokio::test]
async fn a_recorded_call_is_answered_as_declared() {
    let base = fake().await;
    let egress = Served::start(call_api(ports(&base, &base))).await.unwrap();
    let answer = egress
        .call(&SEND_CALL, &[], Some(&notes_call()))
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
}

#[tokio::test]
async fn an_unrecorded_call_is_refused_as_declared() {
    let base = fake().await;
    let egress = Served::start(call_api(ports(NOWHERE, &base)))
        .await
        .unwrap();
    let answer = egress
        .call(&SEND_CALL, &[], Some(&notes_call()))
        .await
        .unwrap();
    assert_eq!(answer.status, 502);
}
