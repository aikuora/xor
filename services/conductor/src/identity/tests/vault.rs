//! A fake of `vault` that keeps its credential contract as `vault` does: it answers each project's
//! key, stores a sealed credential only when it is one of the format, at most its size, sealed for
//! that project's key, naming a provider's kind only as a model key, with a ticket not spent yet,
//! which it then spends, and deletes one. It never
//! opens anything, and remembers every request it was sent.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::{Path, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, put};
use axum::{Json, Router};
use protocol::{SEALED_FORMAT, SEALED_MAX_BYTES, Sealed};
use serde_json::{Value, json};
use tokio::net::TcpListener;

/// conductor's service key, which the fake accepts.
pub const CONDUCTOR_KEY: &str = "conductor-key";
/// The project public key the fake answers, the same for every project.
pub const PUBLIC_KEY: &str = "Hq0b6M6eN0UOm3S5Gm5xP3yE0y3Q4bFq9mZ8wK1c2Dk";

/// What the fake holds and was sent.
#[derive(Default)]
pub struct Held {
    /// Every request, as its method and path.
    pub requests: Vec<(String, String)>,
    /// Each stored credential's body, by project, purpose and name.
    pub stored: BTreeMap<(String, String, String), Value>,
    pub spent: BTreeSet<String>,
    /// The status every delete answers instead, when set.
    pub delete_status: Option<u16>,
    /// Whether a store that kept a credential waits to answer until this is unset.
    pub stores_wait: bool,
    /// Whether a store kept a credential and waits to answer.
    pub store_waiting: bool,
}

#[derive(Clone, Default)]
pub struct Vault(pub Arc<Mutex<Held>>);

impl Vault {
    /// The paths of every request sent with `method`.
    pub fn sent(&self, method: &str) -> Vec<String> {
        let held = self.0.lock().unwrap();
        held.requests
            .iter()
            .filter(|(sent, _)| sent == method)
            .map(|(_, path)| path.clone())
            .collect()
    }

    /// Whether a credential of `purpose` named `name` is stored for `project`.
    pub fn holds(&self, project: &str, purpose: &str, name: &str) -> bool {
        let key = (project.to_owned(), purpose.to_owned(), name.to_owned());
        self.0.lock().unwrap().stored.contains_key(&key)
    }

    /// Answers every delete with `status`, or deletes again when `None`.
    pub fn answer_delete(&self, status: Option<u16>) {
        self.0.lock().unwrap().delete_status = status;
    }

    /// Has each store that keeps a credential wait to answer until `answer_stores`.
    pub fn hold_store_answers(&self) {
        self.0.lock().unwrap().stores_wait = true;
    }

    pub fn answer_stores(&self) {
        self.0.lock().unwrap().stores_wait = false;
    }

    /// Whether a store kept a credential and waits to answer.
    pub fn store_waits(&self) -> bool {
        self.0.lock().unwrap().store_waiting
    }

    /// Waits, once a store kept a credential, until stores answer again.
    async fn answer_when_told(&self) {
        let waits = || self.0.lock().unwrap().stores_wait;
        let waiting = waits();
        self.0.lock().unwrap().store_waiting = waiting;
        while waits() {
            tokio::task::yield_now().await;
        }
        self.0.lock().unwrap().store_waiting = false;
    }
}

/// The id of `project`'s key: the project's own id with another version digit, so each project has
/// its own.
pub fn key_id(project: &str) -> String {
    format!("{}-{}", &project[..23], "000000000001")
}

fn conductors(headers: &HeaderMap) -> bool {
    headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        == Some(&format!("Bearer {CONDUCTOR_KEY}"))
}

fn base64url(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Remembers each request, and refuses any without conductor's key.
async fn remembered(State(vault): State<Vault>, request: Request, next: Next) -> Response {
    let sent = (
        request.method().to_string(),
        request.uri().path().to_owned(),
    );
    vault.0.lock().unwrap().requests.push(sent);
    if conductors(request.headers()) {
        next.run(request).await
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}

async fn key(Path(project): Path<String>) -> Json<Value> {
    Json(json!({"key": key_id(&project), "public_key": PUBLIC_KEY}))
}

/// What `vault` answers a sealed credential for `project`'s `purpose`.
fn judged(
    held: &Held,
    (project, purpose): (&str, &str),
    body: &Bytes,
) -> Result<Sealed, StatusCode> {
    if body.len() > SEALED_MAX_BYTES {
        return Err(StatusCode::PAYLOAD_TOO_LARGE);
    }
    let sealed: Sealed = serde_json::from_slice(body).map_err(|_| StatusCode::BAD_REQUEST)?;
    let formed = sealed.format == SEALED_FORMAT
        && protocol::is_uuid(&sealed.key)
        && protocol::is_uuid(&sealed.ticket)
        && base64url(&sealed.enc)
        && base64url(&sealed.ciphertext)
        && sealed.kind.is_some() == (purpose == "model");
    if !formed {
        return Err(StatusCode::BAD_REQUEST);
    }
    if sealed.key != key_id(project) {
        return Err(StatusCode::UNPROCESSABLE_ENTITY);
    }
    if held.spent.contains(&sealed.ticket) {
        return Err(StatusCode::CONFLICT);
    }
    Ok(sealed)
}

async fn store(
    State(vault): State<Vault>,
    Path(named): Path<(String, String, String)>,
    body: Bytes,
) -> StatusCode {
    let status = kept(&vault, named, &body);
    if status.is_success() {
        vault.answer_when_told().await;
    }
    status
}

/// Keeps a sealed credential by its project, purpose and name, as `vault` would.
fn kept(
    vault: &Vault,
    (project, purpose, name): (String, String, String),
    body: &Bytes,
) -> StatusCode {
    let mut held = vault.0.lock().unwrap();
    let sealed = match judged(&held, (&project, &purpose), body) {
        Ok(sealed) => sealed,
        Err(status) => return status,
    };
    held.spent.insert(sealed.ticket.clone());
    let value = serde_json::to_value(&sealed).unwrap();
    match held.stored.insert((project, purpose, name), value) {
        Some(_) => StatusCode::NO_CONTENT,
        None => StatusCode::CREATED,
    }
}

async fn delete(
    State(vault): State<Vault>,
    Path((project, purpose, name)): Path<(String, String, String)>,
) -> StatusCode {
    let mut held = vault.0.lock().unwrap();
    if let Some(status) = held.delete_status {
        return StatusCode::from_u16(status).unwrap();
    }
    match held.stored.remove(&(project, purpose, name)) {
        Some(_) => StatusCode::NO_CONTENT,
        None => StatusCode::NOT_FOUND,
    }
}

/// The fake `vault`, served until the test ends, and its base URL.
pub async fn fake_vault(vault: Vault) -> String {
    let routes = Router::new()
        .route("/v1/projects/{project}/key", get(key))
        .route(
            "/v1/projects/{project}/credentials/{purpose}/{name}",
            put(store).delete(delete),
        )
        // Any other request is remembered too, and answered as `vault` answers an unknown route.
        .fallback(|| async { StatusCode::NOT_FOUND })
        .layer(middleware::from_fn_with_state(vault.clone(), remembered))
        .with_state(vault);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    base
}

/// A credential sealed as a browser would for `key` with `ticket`: bytes that `vault` alone could
/// open, made up here, since the fake never opens them.
pub fn sealed(key: &str, ticket: &str) -> Value {
    json!({
        "format": 1,
        "key": key,
        "ticket": ticket,
        "enc": "ZIScMTQ3ByCSFmZU51a5DQMpelsVPXzP9nAVK3zW6ts",
        // betterleaks:allow -- made-up sealed bytes of a test, which open nowhere
        "ciphertext": "36_qrdYi1t-s3hkVQmXJw8WBR5e28Ac4KcVDkkk-Mlzmug"
    })
}

/// A model key sealed as a browser would for `key` with `ticket`, for a provider of `kind`.
pub fn sealed_model(key: &str, ticket: &str, kind: &str) -> Value {
    let mut sealed = sealed(key, ticket);
    sealed["kind"] = json!(kind);
    sealed
}
