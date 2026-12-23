//! Each trusted provider's client secret, against conductor's own migrations in PostgreSQL 18: the
//! store, and the operation API's routes served as `conductor serve` serves them, with a fake of
//! `vault` on 127.0.0.1 that records what it is asked to store and answers as a test sets it.

use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::{Path, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{get, put};
use axum::{Json, Router};
use schema::{Operation, Served};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::database::testing::{Database, database};

use crate::platform_api;

use super::super::adapters::postgres::PgTenancy;
use super::super::domain::{Issuers, NewProject};
use super::super::ports::{Claim, TenancyStore};
use super::super::{SignInRefusal, install, sign_in_client};
use super::CREATE;
use crate::vault::VaultApi;

const OPERATION: &str = "external/operation.openapi.json";
const SEALING: Operation = Operation {
    contract: OPERATION,
    method: "POST",
    path: "/v1/projects/{project}/providers/sealing",
};
const CLIENT_SECRET: Operation = Operation {
    contract: OPERATION,
    method: "PUT",
    path: "/v1/projects/{project}/providers/client-secret",
};

const ISSUER: &str = "https://accounts.acme.example";
const OTHER_ISSUER: &str = "https://login.acme.example/tenant";
const CONDUCTOR_KEY: &str = "conductor-key";
const KEY_ID: &str = "00000000-0000-4000-8000-000000000001";
const PUBLIC_KEY: &str = "Hq0b6M6eN0UOm3S5Gm5xP3yE0y3Q4bFq9mZ8wK1c2Dk";
/// A well-formed ticket conductor never issued.
const FORGED_TICKET: &str = "7a1c3e5f-0000-4000-8000-0000000000ff";

/// One store the fake `vault` was asked for: the project, the purpose, the name as `vault` reads
/// it, and the body.
#[derive(Debug, Clone, PartialEq)]
struct Asked {
    project: String,
    purpose: String,
    name: String,
    body: Value,
}

/// What the fake `vault` was asked to store, and how it answers.
#[derive(Clone)]
struct Vault {
    stored: Arc<Mutex<Vec<Asked>>>,
    key_status: Arc<AtomicU16>,
    store_status: Arc<AtomicU16>,
}

impl Vault {
    fn answer_key(&self, status: u16) {
        self.key_status.store(status, Ordering::SeqCst);
    }

    fn answer_store(&self, status: u16) {
        self.store_status.store(status, Ordering::SeqCst);
    }

    fn stored(&self) -> Vec<Asked> {
        self.stored.lock().unwrap().clone()
    }
}

fn conductors(headers: &HeaderMap) -> bool {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        == Some(&format!("Bearer {CONDUCTOR_KEY}"))
}

async fn key(State(vault): State<Vault>, headers: HeaderMap) -> (StatusCode, Json<Value>) {
    let status = StatusCode::from_u16(vault.key_status.load(Ordering::SeqCst)).unwrap();
    match (conductors(&headers), status) {
        (false, _) => (StatusCode::UNAUTHORIZED, Json(json!({"error": "no"}))),
        (true, StatusCode::OK) => (
            status,
            Json(json!({"key": KEY_ID, "public_key": PUBLIC_KEY})),
        ),
        (true, _) => (status, Json(json!({"error": "failed"}))),
    }
}

async fn store(
    State(vault): State<Vault>,
    headers: HeaderMap,
    Path((project, purpose, name)): Path<(String, String, String)>,
    Json(body): Json<Value>,
) -> StatusCode {
    if !conductors(&headers) {
        return StatusCode::UNAUTHORIZED;
    }
    vault.stored.lock().unwrap().push(Asked {
        project,
        purpose,
        name,
        body,
    });
    StatusCode::from_u16(vault.store_status.load(Ordering::SeqCst)).unwrap()
}

/// The fake `vault`, served until the test ends, and its base URL.
async fn fake_vault() -> (Vault, String) {
    let vault = Vault {
        stored: Arc::default(),
        key_status: Arc::new(AtomicU16::new(200)),
        store_status: Arc::new(AtomicU16::new(201)),
    };
    let routes = Router::new()
        .route("/v1/projects/{project}/key", get(key))
        .route(
            "/v1/projects/{project}/credentials/{purpose}/{name}",
            put(store),
        )
        .with_state(vault.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    (vault, base)
}

/// The operation API with the fake `vault`, an operator, and a project of that operator trusting
/// `ISSUER` and `OTHER_ISSUER`.
struct Operator {
    database: Database,
    api: Served,
    vault: Vault,
    credential: String,
    project: String,
}

async fn operator() -> Operator {
    let database = database().await;
    let credential = install(&PgTenancy::new(database.app.clone()))
        .await
        .unwrap()
        .unwrap();
    let (vault, base) = fake_vault().await;
    let client = VaultApi::new(crate::platform::testing::local(&base), CONDUCTOR_KEY);
    let platform = crate::platform::testing::with(&database.app, Some(client), None);
    let api = Served::start(platform_api(platform)).await.unwrap();
    let new = json!({"name": "acme-notes", "oidc": [
        {"issuer": ISSUER, "client_id": "xor-acme"},
        {"issuer": OTHER_ISSUER, "client_id": "xor-acme-login"}
    ]});
    let made = api
        .call_as(&CREATE, &[], Some(&credential), Some(&new))
        .await
        .unwrap();
    let project = made.json::<Value>().unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    Operator {
        database,
        api,
        vault,
        credential,
        project,
    }
}

/// A sealed secret naming `ticket`, as a sealer writes one; the fake `vault` never opens it.
fn sealed(issuer: &str, ticket: &str) -> Value {
    json!({"issuer": issuer, "sealed": {
        "format": 1,
        "key": KEY_ID,
        "ticket": ticket,
        "enc": "ZIScMTQ3ByCSFmZU51a5DQMpelsVPXzP9nAVK3zW6ts",
        "ciphertext": "36_qrdYi1t-s3hkVQmXJw8WBR5e28Ac4KcVDkkk-Mlzmug"
    }})
}

impl Operator {
    /// Asks for the key and a ticket to seal `issuer`'s secret: the status and the answer.
    async fn sealing_as(&self, credential: &str, issuer: &str) -> (u16, Value) {
        let body = json!({"issuer": issuer});
        let answer = self
            .api
            .call_as(&SEALING, &[&self.project], Some(credential), Some(&body))
            .await
            .unwrap();
        (answer.status, answer.json().unwrap_or(Value::Null))
    }

    async fn ticket(&self, issuer: &str) -> String {
        let (status, answer) = self.sealing_as(&self.credential, issuer).await;
        assert_eq!(status, 200, "{answer}");
        assert_eq!(
            (answer["key"].as_str(), answer["public_key"].as_str()),
            (Some(KEY_ID), Some(PUBLIC_KEY))
        );
        answer["ticket"].as_str().unwrap().to_owned()
    }

    async fn store_as(&self, credential: &str, body: &Value) -> u16 {
        self.api
            .call_as(
                &CLIENT_SECRET,
                &[&self.project],
                Some(credential),
                Some(body),
            )
            .await
            .unwrap()
            .status
    }

    async fn store(&self, issuer: &str, ticket: &str) -> u16 {
        self.store_as(&self.credential, &sealed(issuer, ticket))
            .await
    }

    /// The provider's row: its ticket and whether its secret is stored, read as the superuser.
    async fn row(&self, issuer: &str) -> (Option<String>, bool) {
        sqlx::query_as(
            "SELECT secret_ticket::text, client_secret_stored FROM trusted_provider
             WHERE project_id = $1::uuid AND issuer = $2",
        )
        .bind(&self.project)
        .bind(issuer)
        .fetch_one(&self.database.admin)
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn sealing_answers_are_declared_in_postgres() {
    let operator = operator().await;
    let ticket = operator.ticket(ISSUER).await;
    assert!(protocol::is_uuid(&ticket), "{ticket}");
    assert_eq!(operator.row(ISSUER).await, (Some(ticket), false));
    let own = operator.credential.clone();
    assert_eq!(
        operator.sealing_as(&own, "accounts.acme.example").await.0,
        400
    );
    assert_eq!(operator.sealing_as(FORGED_TICKET, ISSUER).await.0, 401);
    let untrusted = "https://elsewhere.example";
    assert_eq!(operator.sealing_as(&own, untrusted).await.0, 404);
    operator.vault.answer_key(500);
    assert_eq!(operator.sealing_as(&own, ISSUER).await.0, 502);
    operator.vault.answer_key(200);
    let ticket = operator.ticket(OTHER_ISSUER).await;
    assert_eq!(operator.store(OTHER_ISSUER, &ticket).await, 201);
    assert_eq!(operator.sealing_as(&own, OTHER_ISSUER).await.0, 409);
}

#[tokio::test]
async fn client_secret_answers_are_declared_in_postgres() {
    let operator = operator().await;
    let own = operator.credential.clone();
    let ticket = operator.ticket(ISSUER).await;
    assert_eq!(
        operator
            .store_as(FORGED_TICKET, &sealed(ISSUER, &ticket))
            .await,
        401
    );
    let malformed = sealed("accounts.acme.example", &ticket);
    assert_eq!(operator.store_as(&own, &malformed).await, 400);
    let untrusted = sealed("https://elsewhere.example", &ticket);
    assert_eq!(operator.store_as(&own, &untrusted).await, 404);
    assert_eq!(operator.store(ISSUER, FORGED_TICKET).await, 409);
    assert_eq!(operator.store(ISSUER, &ticket).await, 201);
    let stored = operator.vault.stored();
    assert_eq!(stored.len(), 1, "only the ticket issued reached vault");
    let expected = Asked {
        project: operator.project.clone(),
        purpose: "oidc-client".to_owned(),
        name: ISSUER.to_owned(),
        body: sealed(ISSUER, &ticket)["sealed"].clone(),
    };
    assert_eq!(stored[0], expected, "passed on unchanged");
    assert_eq!(operator.row(ISSUER).await, (None, true));
}

#[tokio::test]
async fn refusals_of_vault_are_declared_answers_in_postgres() {
    let operator = operator().await;
    for (vault, conductor) in [
        (400, 400),
        (409, 409),
        (413, 413),
        (422, 422),
        (500, 502),
        (403, 502),
    ] {
        operator.vault.answer_store(vault);
        let ticket = operator.ticket(ISSUER).await;
        assert_eq!(
            operator.store(ISSUER, &ticket).await,
            conductor,
            "vault answered {vault}"
        );
        assert_eq!(
            operator.row(ISSUER).await,
            (None, false),
            "vault answered {vault}"
        );
    }
    operator.vault.answer_store(201);
    let ticket = operator.ticket(ISSUER).await;
    assert_eq!(operator.store(ISSUER, &ticket).await, 201);
}

#[tokio::test]
async fn a_ticket_is_accepted_once_in_postgres() {
    let operator = operator().await;
    let older = operator.ticket(ISSUER).await;
    let ticket = operator.ticket(ISSUER).await;
    assert_ne!(older, ticket);
    assert_eq!(
        operator.store(ISSUER, &older).await,
        409,
        "a newer ticket replaced it"
    );
    operator.vault.answer_store(422);
    assert_eq!(operator.store(ISSUER, &ticket).await, 422);
    operator.vault.answer_store(201);
    assert_eq!(
        operator.store(ISSUER, &ticket).await,
        409,
        "it was already accepted"
    );
    assert_eq!(
        operator.store(OTHER_ISSUER, &ticket).await,
        409,
        "it is another provider's"
    );
    assert_eq!(operator.vault.stored().len(), 1);
    let ticket = operator.ticket(ISSUER).await;
    assert_eq!(operator.store(ISSUER, &ticket).await, 201);
    assert_eq!(operator.vault.stored().len(), 2);
}

/// The operator, after the project was made, tries to replace a provider's stored client secret,
/// which would lock out the project admins who sign in through it.
#[tokio::test]
async fn an_operator_replacing_a_stored_client_secret_is_refused_in_postgres() {
    let operator = operator().await;
    let ticket = operator.ticket(ISSUER).await;
    assert_eq!(operator.store(ISSUER, &ticket).await, 201);
    let own = operator.credential.clone();
    assert_eq!(
        operator.sealing_as(&own, ISSUER).await.0,
        409,
        "no new ticket"
    );
    for replay in [ticket.as_str(), FORGED_TICKET] {
        assert_eq!(operator.store(ISSUER, replay).await, 409, "{replay}");
    }
    assert_eq!(
        operator.vault.stored().len(),
        1,
        "vault was never asked again"
    );
    assert_eq!(operator.row(ISSUER).await, (None, true));
}

/// Every route of the operation API, as `method path`, in order.
fn operation_routes() -> Vec<String> {
    let contract: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../contracts/external/operation.openapi.json"
    )))
    .unwrap();
    let mut routes: Vec<String> = contract["paths"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(path, methods)| {
            methods
                .as_object()
                .unwrap()
                .keys()
                .map(move |method| format!("{method} {path}"))
        })
        .collect();
    routes.sort();
    routes
}

/// After a project is made, the operation API offers no route that changes its trusted providers,
/// its first project admin's invitation or where its admins come from, only ones that read its
/// sessions and its usage and the engine's own public key beside those that make it, its deploy
/// credentials and its providers' secrets, and `conductor`'s database role may change only a
/// provider's ticket and stored mark: never its issuer or client id, nor delete it, nor move a
/// project under the team or out of it, nor a claimed admin's row to another person.
#[tokio::test]
async fn an_operator_changing_a_projects_providers_or_admins_is_refused_in_postgres() {
    let operator = operator().await;
    assert_eq!(
        operation_routes(),
        [
            "get /v1/engine/key",
            "get /v1/projects/{project_id}/sessions",
            "get /v1/projects/{project_id}/sessions/{session_id}/trace",
            "get /v1/projects/{project_id}/usage",
            "post /v1/projects",
            "post /v1/projects/{project}/deploy-credentials",
            "post /v1/projects/{project}/providers/sealing",
            "put /v1/projects/{project}/providers/client-secret",
        ]
    );
    for change in [
        "UPDATE trusted_provider SET issuer = 'https://elsewhere.example'",
        "UPDATE trusted_provider SET client_id = 'another'",
        "DELETE FROM trusted_provider",
        "UPDATE invitation SET project_id = project_id",
        "DELETE FROM invitation",
        // A project admin's role, once their invitation named them, is neither moved nor removed.
        "UPDATE project_admin SET subject = 'someone-else'",
        "UPDATE project_admin SET issuer = 'https://elsewhere.example'",
        "UPDATE project_admin SET invitation_id = invitation_id",
        "DELETE FROM project_admin",
        "UPDATE person SET subject = 'someone-else'",
        "DELETE FROM person",
        // The source of a project's admins is fixed when it is made.
        "UPDATE project SET team = true",
        "UPDATE project SET team = false",
        "UPDATE claimed_admin SET person_id = person_id",
        "UPDATE claimed_admin SET project_id = project_id",
    ] {
        // As `conductor` acts on a project: in a transaction scoped to it.
        let mut scoped = operator.database.app.begin().await.unwrap();
        sqlx::query("SELECT set_config('xor.project_id', $1, true)")
            .bind(&operator.project)
            .execute(&mut *scoped)
            .await
            .unwrap();
        let refused = sqlx::query(change).execute(&mut *scoped).await.unwrap_err();
        let code = refused
            .as_database_error()
            .and_then(|error| error.code().map(std::borrow::Cow::into_owned));
        assert!(
            matches!(code.as_deref(), Some("42501")),
            "{change}: {refused}"
        );
    }
    assert_eq!(operator.row(ISSUER).await, (None, false));
}

#[tokio::test]
async fn providers_of_another_operators_project_are_not_found_in_postgres() {
    let operator = operator().await;
    // A second operator, which nothing creates yet; inserted as the superuser.
    let second = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
    sqlx::query(
        "INSERT INTO operator_credential (secret_hash) VALUES (sha256(convert_to($1, 'UTF8')))",
    )
    .bind(second)
    .execute(&operator.database.admin)
    .await
    .unwrap();
    let ticket = operator.ticket(ISSUER).await;
    assert_eq!(operator.sealing_as(second, ISSUER).await.0, 404);
    assert_eq!(
        operator.store_as(second, &sealed(ISSUER, &ticket)).await,
        404
    );
    assert_eq!(operator.vault.stored().len(), 0);
    assert_eq!(operator.row(ISSUER).await, (Some(ticket), false));
}

/// A project of the store's own making, trusting `ISSUER` with the client id `xor-acme`.
async fn made(store: &PgTenancy) -> crate::ids::ProjectId {
    let operator = install(store).await.unwrap().unwrap();
    let operator = store.operator(&operator).await.unwrap().unwrap();
    let providers = [(ISSUER.to_owned(), "xor-acme".to_owned())];
    let project = NewProject::parse("acme", &providers, Issuers::Https).unwrap();
    let (work, created) = store.create_project(&operator, &project).await.unwrap();
    work.commit().await.unwrap();
    created.project
}

#[tokio::test]
async fn a_claim_issues_tickets_and_settles_once_in_postgres() {
    let database = database().await;
    let store = PgTenancy::new(database.app.clone());
    let project = made(&store).await;
    assert!(store.claim(&project, OTHER_ISSUER).await.unwrap().is_none());
    let (state, claim) = store.claim(&project, ISSUER).await.unwrap().unwrap();
    assert_eq!((state.ticket, state.stored), (None, false));
    let ticket = claim.issue_ticket().await.unwrap();
    let (state, claim) = store.claim(&project, ISSUER).await.unwrap().unwrap();
    assert_eq!(state.ticket.as_deref(), Some(ticket.as_str()));
    drop(claim);
    let (state, claim) = store.claim(&project, ISSUER).await.unwrap().unwrap();
    assert_eq!(
        state.ticket.as_deref(),
        Some(ticket.as_str()),
        "dropping changed nothing"
    );
    claim.settle(false).await.unwrap();
    let (state, claim) = store.claim(&project, ISSUER).await.unwrap().unwrap();
    assert_eq!(
        (state.ticket, state.stored),
        (None, false),
        "the ticket is spent"
    );
    claim.settle(true).await.unwrap();
    let (state, claim) = store.claim(&project, ISSUER).await.unwrap().unwrap();
    assert!(state.stored);
    claim.settle(false).await.unwrap();
    assert!(
        store
            .claim(&project, ISSUER)
            .await
            .unwrap()
            .unwrap()
            .0
            .stored,
        "never unmarked"
    );
}

#[tokio::test]
async fn sign_in_through_a_provider_whose_secret_is_not_stored_is_refused_in_postgres() {
    let database = database().await;
    let store = PgTenancy::new(database.app.clone());
    let project = made(&store).await;
    let refused = sign_in_client(&store, &project, ISSUER).await.unwrap_err();
    assert!(matches!(refused, SignInRefusal::NotStored(_)), "{refused}");
    assert!(refused.to_string().contains(ISSUER), "{refused}");
    let untrusted = sign_in_client(&store, &project, OTHER_ISSUER)
        .await
        .unwrap_err();
    assert!(
        matches!(untrusted, SignInRefusal::Untrusted(_)),
        "{untrusted}"
    );
    let (_, claim) = store.claim(&project, ISSUER).await.unwrap().unwrap();
    claim.settle(true).await.unwrap();
    assert_eq!(
        sign_in_client(&store, &project, ISSUER).await.unwrap(),
        "xor-acme"
    );
    // A provider trusted before client ids were kept, inserted as the superuser.
    sqlx::query(
        "INSERT INTO trusted_provider (project_id, issuer, client_secret_stored)
         VALUES ($1::uuid, $2, true)",
    )
    .bind(project.as_str())
    .bind(OTHER_ISSUER)
    .execute(&database.admin)
    .await
    .unwrap();
    let older = sign_in_client(&store, &project, OTHER_ISSUER)
        .await
        .unwrap_err();
    assert!(matches!(older, SignInRefusal::NotStored(_)), "{older}");
}
