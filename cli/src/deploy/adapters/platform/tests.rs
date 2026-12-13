//! The adapter against a stand-in platform that answers as the contracts' examples do.

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, post};
use serde_json::{Value, json};

use super::*;
use crate::deploy::domain::State;
use crate::session::Address;

const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

fn bearer(headers: &HeaderMap) -> &str {
    headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
}

/// The first example of a schema in one of the external contracts.
fn example(document: &str, schema: &str) -> Value {
    let document: Value = serde_json::from_str(document).unwrap();
    document["components"]["schemas"][schema]["examples"][0].clone()
}

const OPERATION: &str = include_str!("../../../../../contracts/external/operation.openapi.json");
const DEPLOY: &str = include_str!("../../../../../contracts/external/deploy.openapi.json");

async fn stand_in() -> String {
    let credential = example(OPERATION, "DeployCredential");
    let issued = credential["credential"].as_str().unwrap().to_owned();
    let platform = Router::new()
        .route(
            "/v1/projects/{project}/deploy-credentials",
            post(move |headers: HeaderMap| async move {
                if bearer(&headers) == "Bearer operator-secret" {
                    (StatusCode::CREATED, axum::Json(credential))
                } else {
                    (
                        StatusCode::UNAUTHORIZED,
                        axum::Json(json!({"error": "no operator"})),
                    )
                }
            }),
        )
        .route(
            "/v1/projects/{project}/versions",
            post(
                move |headers: HeaderMap, body: axum::Json<Value>| async move {
                    let expected = format!("Bearer {issued}");
                    if bearer(&headers) == expected && body["bundle"] == "export {}" {
                        (
                            StatusCode::ACCEPTED,
                            axum::Json(example(DEPLOY, "VersionAccepted")),
                        )
                    } else {
                        (
                            StatusCode::UNAUTHORIZED,
                            axum::Json(json!({"error": "no valid deploy credential"})),
                        )
                    }
                },
            ),
        )
        .route(
            "/v1/projects/{project}/versions/{version}",
            get(|| async { axum::Json(example(DEPLOY, "Version")) }),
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
async fn a_deploy_reads_what_the_contracts_answer() {
    let address = stand_in().await;
    let api = PlatformApi::new(Link::new(&address).unwrap());
    let operator = session(&address, "operator-secret");
    let deploy = api.deploy_credential(&operator, PROJECT).await.unwrap();
    let number = api
        .upload(&deploy, PROJECT, "export {}".to_owned())
        .await
        .unwrap();
    assert_eq!(number, 1);
    let version = api.version(&deploy, PROJECT, number).await.unwrap();
    assert_eq!((version.number, version.state), (1, State::Active));
}

#[tokio::test]
async fn a_refused_credential_is_the_platforms_own_words() {
    let address = stand_in().await;
    let api = PlatformApi::new(Link::new(&address).unwrap());
    let stranger = session(&address, "stranger");
    let refused = api.deploy_credential(&stranger, PROJECT).await.unwrap_err();
    assert_eq!(
        refused,
        PlatformError::Refused {
            status: 401,
            message: "no operator".to_owned()
        }
    );
    let wrong = Credential::parse("wrong").unwrap();
    let upload = api
        .upload(&wrong, PROJECT, "export {}".to_owned())
        .await
        .unwrap_err();
    assert_eq!(
        upload.to_string(),
        "the platform refused the credential (401): no valid deploy credential"
    );
}
