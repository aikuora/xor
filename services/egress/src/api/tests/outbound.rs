//! The OIDC routes answer only what the outbound requests contract declares. A fake provider on
//! 127.0.0.1, served in-process, publishes a discovery document for an issuer whose host egress
//! never reaches, and records every request it receives; a fake `vault` gives the client secret.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use schema::{Operation, Served};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use link::Url;

use super::model_calls::unreached;
use crate::oidc::{self, Clock, Moment, Oidc, Ports, ProviderLinks, VaultSecrets};
use crate::outbound_api;

const OUTBOUND: &str = "internal/outbound.openapi.json";

pub const PROVIDER: Operation = Operation {
    contract: OUTBOUND,
    method: "POST",
    path: "/v1/oidc/provider",
};
pub const TOKEN: Operation = Operation {
    contract: OUTBOUND,
    method: "POST",
    path: "/v1/oidc/token",
};

/// An issuer at a public address egress never reaches: only its configured base.
pub const ISSUER: &str = "https://accounts.acme.example/dex";
pub const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
/// A project `vault` has no client secret for.
pub const NO_SECRET: &str = "7d1e0c52-3f9a-4b6e-9a0d-1c2b3d4e5f60";
/// A client secret with characters that form-encoding changes.
pub const SECRET: &str = "s3cr3t/with+odd&chars";
const VAULT_KEY: &str = "egress-key";
const CLIENT: &str = "xor-console";
/// Nothing listens there.
pub const NOWHERE: &str = "http://127.0.0.1:1";

/// A request a fake received.
#[derive(Debug, Clone)]
pub struct Seen {
    pub method: Method,
    pub path: String,
    pub authorization: Option<String>,
    pub body: String,
}

/// A fake provider: what it publishes, how its token endpoint answers, and what it received.
pub struct Fake {
    pub document: Value,
    pub token: (StatusCode, Value),
    pub seen: Mutex<Vec<Seen>>,
}

impl Fake {
    pub fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }

    /// How many requests reached `suffix`.
    pub fn count(&self, suffix: &str) -> usize {
        let seen = self.seen();
        seen.iter()
            .filter(|seen| seen.path.ends_with(suffix))
            .count()
    }
}

/// The discovery document of `issuer`, every endpoint below it.
pub fn document(issuer: &str) -> Value {
    json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/auth"),
        "token_endpoint": format!("{issuer}/token"),
        "jwks_uri": format!("{issuer}/keys"),
        "response_types_supported": ["code"]
    })
}

pub fn token_response() -> Value {
    json!({"access_token": "an-access-token", "token_type": "Bearer", "id_token": "an-id-token"})
}

async fn answer(
    State(fake): State<Arc<Fake>>,
    method: Method,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Response {
    let path = uri.path().to_owned();
    let authorization = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let seen = Seen {
        method: method.clone(),
        path: path.clone(),
        authorization,
        body,
    };
    fake.seen.lock().unwrap().push(seen);
    if method == Method::GET && path.ends_with("/.well-known/openid-configuration") {
        Json(fake.document.clone()).into_response()
    } else if method == Method::GET && path.ends_with("/keys") {
        Json(json!({"keys": [{"kty": "OKP", "crv": "Ed25519", "kid": "one", "x": "AA"}]}))
            .into_response()
    } else if method == Method::POST && path.ends_with("/token") {
        (fake.token.0, Json(fake.token.1.clone())).into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

/// A fake provider on a free port, and its base URL.
pub async fn provider(document: Value, token: (StatusCode, Value)) -> (String, Arc<Fake>) {
    let fake = Arc::new(Fake {
        document,
        token,
        seen: Mutex::new(Vec::new()),
    });
    let routes = Router::new().fallback(answer).with_state(Arc::clone(&fake));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    (base, fake)
}

/// `vault`, which gives `SECRET` to egress's service key for `PROJECT`'s provider `ISSUER` only.
async fn secret(headers: HeaderMap, Json(asked): Json<Value>) -> (StatusCode, Json<Value>) {
    let bearer = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    if bearer != Some(&format!("Bearer {VAULT_KEY}")) || asked["purpose"] != "oidc-client" {
        return (StatusCode::FORBIDDEN, Json(json!({"error": "not egress"})));
    }
    if asked["project_id"] != PROJECT || asked["issuer"] != ISSUER {
        return (StatusCode::NOT_FOUND, Json(json!({"error": "none"})));
    }
    (StatusCode::OK, Json(json!({"secret": SECRET})))
}

pub async fn vault() -> String {
    let routes = Router::new().route("/v1/credentials", post(secret));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    base
}

/// A clock the test moves by hand.
#[derive(Clone, Default)]
pub struct FakeClock(Arc<AtomicU64>);

impl FakeClock {
    pub fn set(&self, second: u64) {
        self.0.store(second, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Moment {
        Moment(self.0.load(Ordering::SeqCst))
    }
}

/// egress configured with `providers`, issuer to base URL, and `vault` at `vault`, on its clock.
pub async fn egress(providers: &[(&str, &str)], vault: &str, clock: &FakeClock) -> Served {
    let bases: BTreeMap<String, String> = providers
        .iter()
        .map(|(issuer, base)| ((*issuer).to_owned(), (*base).to_owned()))
        .collect();
    let providers = oidc::providers(&bases).unwrap();
    let ports = Ports {
        sites: ProviderLinks::new(&providers).unwrap(),
        secrets: VaultSecrets::new(vault, VAULT_KEY).unwrap(),
        clock: Box::new(clock.clone()) as Box<dyn Clock>,
    };
    Served::start(outbound_api(Oidc::new(&providers, ports), unreached()))
        .await
        .unwrap()
}

/// egress with one provider, `ISSUER` at a fake publishing `document`.
pub async fn one(document: Value, token: (StatusCode, Value)) -> (Served, Arc<Fake>) {
    let (base, fake) = provider(document, token).await;
    let served = egress(&[(ISSUER, &base)], &vault().await, &FakeClock::default()).await;
    (served, fake)
}

pub fn exchange(project: &str) -> Value {
    json!({
        "project_id": project,
        "issuer": ISSUER,
        "client_id": CLIENT,
        "code": "the-code",
        "verifier": "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
        "redirect_uri": "https://xor.acme.example/v1/sign-in/callback"
    })
}

pub fn ok() -> (StatusCode, Value) {
    (StatusCode::OK, token_response())
}

#[tokio::test]
async fn a_provider_is_answered_as_declared_from_its_configured_base() {
    let (egress, fake) = one(document(ISSUER), ok()).await;
    let answer = egress
        .call(
            &PROVIDER,
            &[],
            Some(&json!({"issuer": ISSUER, "kid": "one"})),
        )
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
    let provider: Value = answer.json().unwrap();
    assert_eq!(provider["authorization_endpoint"], format!("{ISSUER}/auth"));
    assert_eq!(provider["key_set"]["keys"][0]["kid"], "one");
    let paths: Vec<String> = fake.seen().into_iter().map(|seen| seen.path).collect();
    assert_eq!(
        paths,
        ["/dex/.well-known/openid-configuration", "/dex/keys"]
    );
}

#[tokio::test]
async fn an_issuer_not_configured_is_refused_as_declared() {
    let (egress, _) = one(document(ISSUER), ok()).await;
    let other = json!({"issuer": "https://other.example"});
    let answer = egress.call(&PROVIDER, &[], Some(&other)).await.unwrap();
    assert_eq!(answer.status, 404);
    let mut asked = exchange(PROJECT);
    asked["issuer"] = "https://other.example".into();
    assert_eq!(
        egress.call(&TOKEN, &[], Some(&asked)).await.unwrap().status,
        404
    );
}

#[tokio::test]
async fn a_request_outside_the_contract_is_refused_as_declared() {
    let (egress, fake) = one(document(ISSUER), ok()).await;
    let long_kid = json!({"issuer": ISSUER, "kid": "k".repeat(256)});
    let mut short_verifier = exchange(PROJECT);
    short_verifier["verifier"] = "v".into();
    let mut surprise = exchange(PROJECT);
    surprise["client_secret"] = "mine".into();
    for (operation, body, status) in [
        (&PROVIDER, json!({"kid": "one"}), 400),
        (&PROVIDER, long_kid, 400),
        (&TOKEN, short_verifier, 400),
        (&TOKEN, surprise, 400),
        (&TOKEN, json!({"code": "c".repeat(20 * 1024)}), 413),
    ] {
        let answer = egress.call(operation, &[], Some(&body)).await.unwrap();
        assert_eq!(answer.status, status, "{body}");
    }
    assert!(fake.seen().is_empty());
}

/// The form fields of a body egress posted.
pub fn form(body: &str) -> BTreeMap<String, String> {
    let url = Url::parse(&format!("http://form.test/?{body}")).unwrap();
    url.query_pairs().into_owned().collect()
}

#[tokio::test]
async fn a_code_is_exchanged_with_basic_authentication_as_declared() {
    let (egress, fake) = one(document(ISSUER), ok()).await;
    let answer = egress
        .call(&TOKEN, &[], Some(&exchange(PROJECT)))
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
    assert_eq!(
        answer.json::<Value>().unwrap()["response"],
        token_response()
    );
    let posted = fake.seen().pop().unwrap();
    assert_eq!(
        (posted.method, posted.path.as_str()),
        (Method::POST, "/dex/token")
    );
    let pair = STANDARD.encode("xor-console:s3cr3t%2Fwith%2Bodd%26chars");
    assert_eq!(posted.authorization, Some(format!("Basic {pair}")));
    let fields = form(&posted.body);
    assert_eq!(fields["grant_type"], "authorization_code");
    assert_eq!(fields["code"], "the-code");
    assert_eq!(
        fields["redirect_uri"],
        "https://xor.acme.example/v1/sign-in/callback"
    );
    assert_eq!(
        fields["code_verifier"],
        "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
    );
    assert!(!fields.contains_key("client_secret"));
}

#[tokio::test]
async fn a_code_is_exchanged_with_the_secret_in_the_form_when_basic_is_not_listed() {
    let mut published = document(ISSUER);
    published["token_endpoint_auth_methods_supported"] = json!(["client_secret_post"]);
    let (egress, fake) = one(published, ok()).await;
    let answer = egress
        .call(&TOKEN, &[], Some(&exchange(PROJECT)))
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
    let posted = fake.seen().pop().unwrap();
    assert_eq!(posted.authorization, None);
    let fields = form(&posted.body);
    assert_eq!(fields["client_id"], CLIENT);
    assert_eq!(fields["client_secret"], SECRET);
}

#[tokio::test]
async fn each_failure_of_a_code_exchange_is_declared_apart() {
    let refusal = (StatusCode::BAD_REQUEST, json!({"error": "invalid_grant"}));
    let (refusing, _) = one(document(ISSUER), refusal).await;
    let refused = refusing.call(&TOKEN, &[], Some(&exchange(PROJECT))).await;
    assert_eq!(refused.unwrap().status, 422);
    let (egress, fake) = one(document(ISSUER), ok()).await;
    let no_secret = egress.call(&TOKEN, &[], Some(&exchange(NO_SECRET))).await;
    assert_eq!(no_secret.unwrap().status, 409);
    assert_eq!(fake.count("/token"), 0);
    let unreachable =
        self::egress(&[(ISSUER, NOWHERE)], &vault().await, &FakeClock::default()).await;
    for (operation, body) in [
        (&PROVIDER, json!({"issuer": ISSUER})),
        (&TOKEN, exchange(PROJECT)),
    ] {
        let answer = unreachable.call(operation, &[], Some(&body)).await.unwrap();
        assert_eq!(answer.status, 502);
    }
}
