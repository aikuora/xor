//! Tenancy against conductor's own migrations in PostgreSQL 18, through the operation API as
//! `conductor serve` serves it, so every answer is one the contract declares. Each provider's
//! client secret has its own tests, in `providers`, with a fake of `vault`, team projects theirs,
//! in `team`, and the person a deploy credential names theirs, in `deployers`.

mod deployers;
mod providers;
mod team;

use schema::{Operation, Served};
use serde_json::{Value, json};

use crate::database::testing::database;
use crate::platform;
use crate::platform_api;

use super::{Issuers, PgTenancy, install};

const OPERATION: &str = "external/operation.openapi.json";
const CREATE: Operation = Operation {
    contract: OPERATION,
    method: "POST",
    path: "/v1/projects",
};
const DEPLOY_CREDENTIAL: Operation = Operation {
    contract: OPERATION,
    method: "POST",
    path: "/v1/projects/{project}/deploy-credentials",
};

fn new_project(name: &str) -> Value {
    json!({"name": name, "oidc": [
        {"issuer": "https://accounts.acme.example", "client_id": "xor-acme"}
    ]})
}

async fn status(
    api: &Served,
    operation: &Operation<'_>,
    values: &[&str],
    bearer: Option<&str>,
    body: Option<Value>,
) -> u16 {
    api.call_as(operation, values, bearer, body.as_ref())
        .await
        .unwrap()
        .status
}

#[tokio::test]
async fn the_operator_credential_is_made_once_in_postgres() {
    let database = database().await;
    let store = PgTenancy::new(database.app.clone());
    let secret = install(&store).await.unwrap().unwrap();
    assert!(protocol::is_uuid(&secret), "{secret}");
    assert_eq!(install(&store).await.unwrap(), None);
    let stored: Vec<u8> = sqlx::query_scalar("SELECT secret_hash FROM operator_credential")
        .fetch_one(&database.admin)
        .await
        .unwrap();
    assert_ne!(stored, secret.as_bytes(), "only the hash is kept");
}

#[tokio::test]
async fn operation_answers_are_declared_in_postgres() {
    let database = database().await;
    let operator = install(&PgTenancy::new(database.app.clone()))
        .await
        .unwrap()
        .unwrap();
    let api = Served::start(platform_api(platform::without_vault(&database.app)))
        .await
        .unwrap();
    let made: Value = api
        .call_as(
            &CREATE,
            &[],
            Some(&operator),
            Some(&new_project("acme-notes")),
        )
        .await
        .unwrap()
        .json()
        .unwrap();
    let project = made["id"].as_str().unwrap();
    let invitation = made["invitation"].as_str().unwrap();
    let token = invitation
        .strip_prefix(&format!("/console/{project}/invitations/"))
        .unwrap();
    assert!(protocol::is_uuid(token), "{invitation}");
    let spaced =
        json!({"name": "x", "oidc": [{"issuer": "https://a.example", "client_id": "a b"}]});
    for invalid in [new_project(""), spaced] {
        let refused = status(&api, &CREATE, &[], Some(&operator), Some(invalid)).await;
        assert_eq!(refused, 400);
    }
    let wrong = Some("3c9e1f70-2b4d-4e8a-a1c5-7d6f0e2b9a83");
    assert_eq!(
        status(&api, &CREATE, &[], wrong, Some(new_project("x"))).await,
        401
    );
    assert_eq!(
        status(&api, &CREATE, &[], None, Some(new_project("x"))).await,
        401
    );
    let credential = api
        .call_as(&DEPLOY_CREDENTIAL, &[project], Some(&operator), None)
        .await
        .unwrap();
    assert_eq!(credential.status, 201);
    assert_eq!(
        status(&api, &DEPLOY_CREDENTIAL, &[project], wrong, None).await,
        401
    );
    let nothing = "7a1c3e5f-0000-4000-8000-0000000000ff";
    assert_eq!(
        status(&api, &DEPLOY_CREDENTIAL, &[nothing], Some(&operator), None).await,
        404
    );
    assert_eq!(
        status(&api, &DEPLOY_CREDENTIAL, &["nope"], Some(&operator), None).await,
        404
    );
}

#[tokio::test]
async fn a_project_of_another_operator_is_not_found_in_postgres() {
    let database = database().await;
    let first = install(&PgTenancy::new(database.app.clone()))
        .await
        .unwrap()
        .unwrap();
    // A second operator, which nothing creates yet; inserted as the superuser.
    let second = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
    sqlx::query(
        "INSERT INTO operator_credential (secret_hash) VALUES (sha256(convert_to($1, 'UTF8')))",
    )
    .bind(second)
    .execute(&database.admin)
    .await
    .unwrap();
    let api = Served::start(platform_api(platform::without_vault(&database.app)))
        .await
        .unwrap();
    let made: Value = api
        .call_as(&CREATE, &[], Some(&first), Some(&new_project("first's")))
        .await
        .unwrap()
        .json()
        .unwrap();
    let project = made["id"].as_str().unwrap();
    assert_eq!(
        status(&api, &DEPLOY_CREDENTIAL, &[project], Some(second), None).await,
        404
    );
}

#[tokio::test]
async fn a_local_issuer_is_trusted_only_on_a_platform_on_one_machine_in_postgres() {
    let database = database().await;
    let operator = install(&PgTenancy::new(database.app.clone()))
        .await
        .unwrap()
        .unwrap();
    let local = |name: &str| {
        json!({"name": name, "oidc": [
            {"issuer": "http://localhost:5556/dex", "client_id": "xor-local"}
        ]})
    };
    let https = Served::start(platform_api(platform::without_vault(&database.app)))
        .await
        .unwrap();
    let refused = https
        .call_as(&CREATE, &[], Some(&operator), Some(&local("refused")))
        .await
        .unwrap();
    assert_eq!(refused.status, 400);
    let reason = String::from_utf8_lossy(&refused.body);
    assert!(reason.contains("local issuer"), "{reason}");
    let mut on_one_machine = platform::without_vault(&database.app);
    on_one_machine.issuers = Issuers::Local;
    let one_machine = Served::start(platform_api(on_one_machine)).await.unwrap();
    assert_eq!(
        status(
            &one_machine,
            &CREATE,
            &[],
            Some(&operator),
            Some(local("local"))
        )
        .await,
        201
    );
    let plain = json!({"name": "plain", "oidc": [
        {"issuer": "http://accounts.acme.example", "client_id": "xor-acme"}
    ]});
    assert_eq!(
        status(&one_machine, &CREATE, &[], Some(&operator), Some(plain)).await,
        400
    );
}
