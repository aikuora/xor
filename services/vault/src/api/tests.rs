//! vault's document is the committed contract, and every answer its served route gives is one it
//! declares.

use std::collections::BTreeMap;

use schema::{Operation, Served, committed};
use serde_json::json;

use crate::credential_api;
use crate::credentials::{ConfiguredCredentials, Credential};

use super::credential;

const CREDENTIAL: &str = "internal/credential.openapi.json";

const OPEN_CREDENTIAL: Operation = Operation {
    contract: CREDENTIAL,
    method: "POST",
    path: "/v1/credentials",
};

#[test]
fn its_documents_are_committed() {
    let document = credential().into_openapi().to_pretty_json().unwrap();
    committed(CREDENTIAL, &document).unwrap();
}

/// The credential request of a run's call through `connector`.
fn asking(connector: &str) -> serde_json::Value {
    json!({"request": {
        "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
        "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "connector": connector,
        "endpoint": "create",
        "method": "POST",
        "path": "/notes"
    }})
}

#[tokio::test]
async fn credential_answers_are_declared() {
    let key = Credential::new("a-key".to_owned()).unwrap();
    let source = ConfiguredCredentials::new(BTreeMap::from([("notes".to_owned(), key)]));
    let vault = Served::start(credential_api(source)).await.unwrap();
    let found = vault
        .call(&OPEN_CREDENTIAL, &[], Some(&asking("notes")))
        .await
        .unwrap();
    assert_eq!(found.status, 200);
    let missing = vault
        .call(&OPEN_CREDENTIAL, &[], Some(&asking("billing")))
        .await
        .unwrap();
    assert_eq!(missing.status, 404);
}
