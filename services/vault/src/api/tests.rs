//! vault's documents are the committed contracts, and every answer its served routes give is one
//! they declare. Answers that need the store run against vault's own migrations in PostgreSQL 18,
//! in tests whose names end in `in_postgres`, with a fake of `OpenBao`'s Transit engine on 127.0.0.1
//! as the key service.

mod attacks;
mod model_keys;
mod requests;

use std::sync::OnceLock;

use axum::http::{HeaderMap, StatusCode, header::AUTHORIZATION};
use axum::routing::post;
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::{ProviderKind, Purpose, RequestKeys, RequestPurpose, sealed_info};
use schema::{Operation, Served, committed};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use crate::credential_api;
use crate::database::testing::{Database, PROJECT, database};
use crate::keys::seal;
use crate::vault::{Start, Vault};

use super::credential;

const CREDENTIAL: &str = "internal/credential.openapi.json";
const SEALED: &str = "external/sealed.schema.json";
/// The sealed format's version, set here and never taken from the crate's.
const SEALED_VERSION: &str = "0.2.0";

const READ_KEY: Operation = Operation {
    contract: CREDENTIAL,
    method: "GET",
    path: "/v1/projects/{project}/key",
};
const STORE: Operation = Operation {
    contract: CREDENTIAL,
    method: "PUT",
    path: "/v1/projects/{project}/credentials/{purpose}/{name}",
};
const DELETE: Operation = Operation {
    contract: CREDENTIAL,
    method: "DELETE",
    path: "/v1/projects/{project}/credentials/{purpose}/{name}",
};
const OPEN: Operation = Operation {
    contract: CREDENTIAL,
    method: "POST",
    path: "/v1/credentials",
};

const CONDUCTOR_KEY: &str = "conductor-key";
const EGRESS_KEY: &str = "egress-key";
const TRANSIT_TOKEN: &str = "transit-token";
const ISSUER: &str = "https://accounts.acme.example";
/// The issuer as a path segment.
const ISSUER_SEGMENT: &str = "https%3A%2F%2Faccounts.acme.example";

/// The sealed format's JSON Schema, generated from `protocol`'s type with its own version.
fn sealed_schema() -> String {
    let mut schema = schemars::schema_for!(protocol::Sealed);
    schema.insert("x-version".to_owned(), SEALED_VERSION.into());
    serde_json::to_string_pretty(&schema).unwrap()
}

#[test]
fn its_documents_are_committed() {
    let document = credential().into_openapi().to_pretty_json().unwrap();
    committed(CREDENTIAL, &document).unwrap();
    committed(SEALED, &sealed_schema()).unwrap();
}

#[test]
fn the_committed_sealed_schema_holds_its_example_and_refuses_unknown_fields() {
    let document = schema::contracts().join(SEALED);
    let written: Value =
        serde_json::from_str(&std::fs::read_to_string(&document).unwrap()).unwrap();
    let example = &written["examples"][0];
    let typed: protocol::Sealed = serde_json::from_value(example.clone()).unwrap();
    assert_eq!(&serde_json::to_value(typed).unwrap(), example);
    let mut schemas = schema::Schemas::default();
    assert_eq!(
        schemas.validate(&document, "#", example).unwrap(),
        Vec::<String>::new()
    );
    let mut surprise = example.clone();
    surprise["secret"] = "in clear".into();
    assert_ne!(
        schemas.validate(&document, "#", &surprise).unwrap(),
        Vec::<String>::new()
    );
}

/// A fake of `OpenBao`'s Transit engine that answers only `TRANSIT_TOKEN`: its ciphertext is the
/// plaintext behind a prefix, which is enough to show vault keeps only what the key service gave.
async fn transit() -> String {
    fn allowed(headers: &HeaderMap) -> bool {
        headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            == Some(&format!("Bearer {TRANSIT_TOKEN}"))
    }
    let encrypt = |headers: HeaderMap, Json(body): Json<Value>| async move {
        let plaintext = body["plaintext"].as_str().unwrap_or_default();
        let data = json!({"data": {"ciphertext": format!("vault:v1:{plaintext}")}});
        if allowed(&headers) {
            (StatusCode::OK, Json(data))
        } else {
            (StatusCode::FORBIDDEN, Json(json!({})))
        }
    };
    let decrypt = |headers: HeaderMap, Json(body): Json<Value>| async move {
        let ciphertext = body["ciphertext"].as_str().unwrap_or_default();
        let plaintext = ciphertext.trim_start_matches("vault:v1:");
        let data = json!({"data": {"plaintext": plaintext}});
        if allowed(&headers) {
            (StatusCode::OK, Json(data))
        } else {
            (StatusCode::FORBIDDEN, Json(json!({})))
        }
    };
    let routes = Router::new()
        .route("/v1/transit/encrypt/xor-master", post(encrypt))
        .route("/v1/transit/decrypt/xor-master", post(decrypt));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    base
}

/// vault served as `vault serve` serves it, on its own database.
pub struct Stack {
    pub database: Database,
    pub vault: Served,
}

pub async fn stack() -> Stack {
    let database = database().await;
    let transit = transit().await;
    let start = Start {
        openbao: link::Link::new(&transit).unwrap(),
        openbao_token: TRANSIT_TOKEN,
        conductor_key: CONDUCTOR_KEY,
        egress_key: EGRESS_KEY,
        requests: conductors_keys().checkers(),
    };
    let vault = Vault::start(&database.app, &start).await.unwrap();
    let vault = Served::start(credential_api(vault)).await.unwrap();
    Stack { database, vault }
}

/// A project's key, as `conductor` reads it: its id and its public key's bytes.
pub struct Key {
    pub id: String,
    pub public: Vec<u8>,
}

pub async fn key(vault: &Served, project: &str) -> Key {
    let answer = vault
        .call_as(&READ_KEY, &[project], Some(CONDUCTOR_KEY), None)
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
    let key: protocol::ProjectKey = answer.json().unwrap();
    Key {
        id: key.key,
        public: URL_SAFE_NO_PAD.decode(key.public_key).unwrap(),
    }
}

/// A ticket `conductor` could have issued, the `n`th of a test.
pub fn ticket(n: u8) -> String {
    format!("9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c{n:02x}")
}

/// What a sealer is told to seal for: a project, a purpose, a name, a model provider's kind and a
/// ticket.
pub struct For<'a> {
    pub project: &'a str,
    pub purpose: Purpose,
    pub name: &'a str,
    pub kind: Option<ProviderKind>,
    pub ticket: &'a str,
}

/// `secret` sealed for `key` with the `info` of `sealing`, naming `ticket` and the kind of
/// `sealing` in the object, as a sealer writes it.
pub fn sealed(key: &Key, sealing: &For<'_>, ticket: &str, secret: &str) -> Value {
    let info = sealed_info(
        sealing.project,
        sealing.purpose,
        sealing.name,
        sealing.kind,
        sealing.ticket,
    );
    let (enc, ciphertext) = seal(&key.public, &info, secret.as_bytes());
    let mut sealed = json!({
        "format": 1,
        "key": key.id,
        "ticket": ticket,
        "enc": URL_SAFE_NO_PAD.encode(enc),
        "ciphertext": URL_SAFE_NO_PAD.encode(ciphertext)
    });
    if let Some(kind) = sealing.kind {
        sealed["kind"] = kind.as_str().into();
    }
    sealed
}

/// `secret` sealed exactly as the notes connector of `project`, with `ticket`.
pub fn notes(key: &Key, project: &str, ticket: &str, secret: &str) -> Value {
    let sealing = For {
        project,
        purpose: Purpose::Connector,
        name: "notes",
        kind: None,
        ticket,
    };
    sealed(key, &sealing, ticket, secret)
}

/// Stores `body` as `conductor` would, in `project`'s entry `purpose`/`name`; the status.
pub async fn store(vault: &Served, path: [&str; 3], body: &Value) -> u16 {
    vault
        .call_as(&STORE, &path, Some(CONDUCTOR_KEY), Some(body))
        .await
        .unwrap()
        .status
}

/// The request key `conductor` signs every test's requests with, whose public half vault checks.
pub fn conductors_keys() -> &'static RequestKeys {
    static KEYS: OnceLock<RequestKeys> = OnceLock::new();
    KEYS.get_or_init(|| RequestKeys::read(&protocol::testing::key_line().unwrap()).unwrap())
}

/// The request `keys` sign for what `asked` names, its project and its purpose's claims, issued at
/// `now` under an id of its own.
pub fn signed_by(keys: &RequestKeys, asked: &Value, now: i64) -> String {
    let mut purpose = asked.clone();
    let project = purpose
        .as_object_mut()
        .unwrap()
        .remove("project_id")
        .unwrap();
    let purpose: RequestPurpose = serde_json::from_value(purpose).unwrap();
    keys.issue(project.as_str().unwrap(), purpose, now).unwrap()
}

/// The request `conductor` signs now for what `asked` names.
pub fn signed(asked: &Value) -> String {
    signed_by(conductors_keys(), asked, protocol::unix_now())
}

/// Opens the credential `asked` names as `egress` would, with a request `conductor` signed for it
/// now: the status, and the secret when it answered one.
pub async fn open(vault: &Served, asked: &Value) -> (u16, Option<String>) {
    open_with(vault, &json!({"request": signed(asked)})).await
}

/// Asks vault to open a credential with `body`, as `egress` would: the status, and the secret when
/// it answered one.
pub async fn open_with(vault: &Served, body: &Value) -> (u16, Option<String>) {
    let answer = vault
        .call_as(&OPEN, &[], Some(EGRESS_KEY), Some(body))
        .await
        .unwrap();
    let secret = (answer.status == 200).then(|| {
        answer.json::<Value>().unwrap()["secret"]
            .as_str()
            .unwrap()
            .to_owned()
    });
    (answer.status, secret)
}

/// What the request of a call through `connector` of `project` names.
pub fn connector(project: &str, connector: &str) -> Value {
    json!({
        "purpose": "connector",
        "project_id": project,
        "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "step_id": "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b",
        "sequence": 1,
        "connector": connector,
        "endpoint": "create",
        "method": "POST",
        "path": "/notes",
        "facts": "{\"text\":\"hello\"}"
    })
}

/// What the request of a code exchange of `project` with `issuer` names.
pub fn oidc_client(project: &str, issuer: &str) -> Value {
    json!({"purpose": "oidc-client", "project_id": project, "issuer": issuer})
}

/// What the request of a model call to the provider `name` of `project`, of `kind`, names.
pub fn model(project: &str, name: &str, kind: ProviderKind) -> Value {
    json!({
        "purpose": "model",
        "project_id": project,
        "session_id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
        "session_step": "t1/a1/1",
        "provider": {"name": name, "kind": kind.as_str()},
        "model": "claude-sonnet-4-5"
    })
}

#[tokio::test]
async fn a_sealed_credential_is_stored_opened_for_egress_replaced_and_deleted_in_postgres() {
    let Stack { database, vault } = stack().await;
    let key = key(&vault, PROJECT).await;
    assert_eq!(
        key.id,
        self::key(&vault, PROJECT).await.id,
        "one key per project"
    );
    let notes_path = [PROJECT, "connector", "notes"];
    assert_eq!(
        store(
            &vault,
            notes_path,
            &notes(&key, PROJECT, &ticket(1), "sealed-key")
        )
        .await,
        201
    );
    assert_eq!(
        open(&vault, &connector(PROJECT, "notes")).await,
        (200, Some("sealed-key".to_owned()))
    );
    assert_eq!(
        store(
            &vault,
            notes_path,
            &notes(&key, PROJECT, &ticket(2), "newer-key")
        )
        .await,
        204
    );
    assert_eq!(
        open(&vault, &connector(PROJECT, "notes"))
            .await
            .1
            .as_deref(),
        Some("newer-key")
    );
    let deleted = vault
        .call_as(&DELETE, &notes_path, Some(CONDUCTOR_KEY), None)
        .await
        .unwrap();
    assert_eq!(deleted.status, 204);
    let again = vault
        .call_as(&DELETE, &notes_path, Some(CONDUCTOR_KEY), None)
        .await
        .unwrap();
    assert_eq!(again.status, 404);
    assert_eq!(open(&vault, &connector(PROJECT, "notes")).await.0, 404);
    let stored: Vec<Vec<u8>> = sqlx::query_scalar("SELECT ciphertext FROM sealed_credential")
        .fetch_all(&database.admin)
        .await
        .unwrap();
    assert_eq!(stored, Vec::<Vec<u8>>::new());
}

#[tokio::test]
async fn an_oidc_client_secret_is_only_ever_sealed_in_postgres() {
    let Stack {
        vault,
        database: _database,
    } = stack().await;
    assert_eq!(open(&vault, &oidc_client(PROJECT, ISSUER)).await.0, 404);
    let key = key(&vault, PROJECT).await;
    let sealing = For {
        project: PROJECT,
        purpose: Purpose::OidcClient,
        name: ISSUER,
        kind: None,
        ticket: &ticket(1),
    };
    let body = sealed(&key, &sealing, &ticket(1), "client-secret");
    assert_eq!(
        store(&vault, [PROJECT, "oidc-client", ISSUER_SEGMENT], &body).await,
        201
    );
    assert_eq!(
        open(&vault, &oidc_client(PROJECT, ISSUER)).await,
        (200, Some("client-secret".to_owned()))
    );
}

/// Attack 2: each route answers only its own caller; any other unit, and anyone without a known
/// service key, is refused.
#[tokio::test]
async fn only_conductor_reads_keys_and_stores_or_deletes_credentials_in_postgres() {
    let Stack {
        vault,
        database: _database,
    } = stack().await;
    let key = key(&vault, PROJECT).await;
    let body = notes(&key, PROJECT, &ticket(1), "sealed-key");
    let path = [PROJECT, "connector", "notes"];
    for (bearer, status) in [(Some(EGRESS_KEY), 403), (Some("a-guess"), 401), (None, 401)] {
        let read = vault
            .call_as(&READ_KEY, &[PROJECT], bearer, None)
            .await
            .unwrap();
        assert_eq!(read.status, status, "{bearer:?}");
        let stored = vault
            .call_as(&STORE, &path, bearer, Some(&body))
            .await
            .unwrap();
        assert_eq!(stored.status, status, "{bearer:?}");
        let deleted = vault.call_as(&DELETE, &path, bearer, None).await.unwrap();
        assert_eq!(deleted.status, status, "{bearer:?}");
    }
    assert_eq!(store(&vault, path, &body).await, 201);
}

/// Attack 2: only `egress` opens a credential; `conductor`, a guessed key and an anonymous caller
/// are refused, the credential unseen and the request not spent.
#[tokio::test]
async fn only_egress_opens_a_credential_in_postgres() {
    let Stack {
        vault,
        database: _database,
    } = stack().await;
    let key = key(&vault, PROJECT).await;
    let sealed = notes(&key, PROJECT, &ticket(1), "sealed-key");
    assert_eq!(
        store(&vault, [PROJECT, "connector", "notes"], &sealed).await,
        201
    );
    let request = json!({"request": signed(&connector(PROJECT, "notes"))});
    for (bearer, status) in [
        (Some(CONDUCTOR_KEY), 403),
        (Some("a-guess"), 401),
        (None, 401),
    ] {
        let answer = vault
            .call_as(&OPEN, &[], bearer, Some(&request))
            .await
            .unwrap();
        assert_eq!(answer.status, status, "{bearer:?}");
        assert!(!String::from_utf8_lossy(&answer.body).contains("sealed-key"));
    }
    assert_eq!(open_with(&vault, &request).await.0, 200);
}
