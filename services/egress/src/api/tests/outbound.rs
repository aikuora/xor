//! The OIDC routes answer only what the outbound requests contract declares. A fake provider on
//! 127.0.0.1, served in-process, publishes a discovery document for an issuer whose host egress
//! never reaches, and records every request it receives; a provider shaped as Google is two such
//! fakes, one for its issuer and one for the origin of its key set; a fake `vault` gives the client
//! secret.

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

use super::model_calls::{CALL_MODEL, unreached};
use super::{OUTBOUND_KEY, RECORD_KEY, caller};
use crate::oidc::{self, Clock, Moment, Oidc, Ports, ProviderLinks, Reach, VaultSecrets};
use crate::outbound_api;
use crate::testing::{claims, oidc_request};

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

/// An issuer egress is configured to reach Google at, its key set at another origin.
pub const GOOGLE: &str = "https://accounts.google.com";
/// The path Google publishes its key set at, on that other origin.
pub const GOOGLE_CERTS: &str = "/oauth2/v3/certs";
/// The paths a fake answers its key set at.
const KEY_SETS: [&str; 2] = ["/keys", GOOGLE_CERTS];

/// A fake provider: what it publishes, the key set it answers now, how its token endpoint answers,
/// and what it received.
pub struct Fake {
    pub document: Value,
    pub keys: Mutex<Value>,
    pub token: (StatusCode, Value),
    pub seen: Mutex<Vec<Seen>>,
}

/// A key set of one key, `kid`.
pub fn key_set(kid: &str) -> Value {
    json!({"keys": [{"kty": "OKP", "crv": "Ed25519", "kid": kid, "x": "AA"}]})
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
    } else if method == Method::GET && KEY_SETS.iter().any(|keys| path.ends_with(keys)) {
        Json(fake.keys.lock().unwrap().clone()).into_response()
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
        keys: Mutex::new(key_set("one")),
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
    let named = claims(&asked["request"]);
    if bearer != Some(&format!("Bearer {VAULT_KEY}")) || named["purpose"] != "oidc-client" {
        return (StatusCode::FORBIDDEN, Json(json!({"error": "not egress"})));
    }
    if named["project_id"] != PROJECT || named["issuer"] != ISSUER {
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
    let reaches = providers
        .iter()
        .map(|(issuer, base)| ((*issuer).to_owned(), Reach::Base((*base).to_owned())))
        .collect();
    reached(reaches, vault, clock).await
}

/// egress configured with `reaches`, issuer to where it is reached, and `vault` at `vault`, on its
/// clock, asked as `conductor` asks it.
pub async fn reached(reaches: BTreeMap<String, Reach>, vault: &str, clock: &FakeClock) -> Served {
    unkeyed(reaches, vault, clock).await.with_key(OUTBOUND_KEY)
}

/// egress as `reached` serves it, asked with no key but the one each call names.
async fn unkeyed(reaches: BTreeMap<String, Reach>, vault: &str, clock: &FakeClock) -> Served {
    let providers = oidc::providers(&reaches).unwrap();
    let ports = Ports {
        requests: crate::testing::checkers(),
        sites: ProviderLinks::new(&providers).unwrap(),
        secrets: VaultSecrets::new(super::local(vault), VAULT_KEY),
        clock: Box::new(clock.clone()) as Box<dyn Clock>,
    };
    Served::start(outbound_api(
        Oidc::new(&providers, ports),
        unreached(),
        caller(),
    ))
    .await
    .unwrap()
}

/// egress with one provider, `ISSUER` at a fake publishing `document`.
pub async fn one(document: Value, token: (StatusCode, Value)) -> (Served, Arc<Fake>) {
    let (base, fake) = provider(document, token).await;
    let served = egress(&[(ISSUER, &base)], &vault().await, &FakeClock::default()).await;
    (served, fake)
}

/// Google's discovery document, its key set at `keys`, another origin than its issuer's, and its
/// token endpoint at a third.
pub fn google_document(keys: &str) -> Value {
    json!({
        "issuer": GOOGLE,
        "authorization_endpoint": format!("{GOOGLE}/o/oauth2/v2/auth"),
        "token_endpoint": "https://oauth2.googleapis.com/token",
        "jwks_uri": format!("{keys}{GOOGLE_CERTS}"),
        "response_types_supported": ["code", "token", "id_token"],
        "id_token_signing_alg_values_supported": ["RS256"]
    })
}

/// A provider shaped as Google: a fake of its issuer, publishing the document `published` makes
/// from the key set's origin, and a fake of that origin; egress is configured with both, the
/// second as the issuer's `keys`. Its fakes are the issuer's, then the key set's.
pub async fn google(published: impl FnOnce(&str) -> Value) -> (Served, Arc<Fake>, Arc<Fake>) {
    let (keys_base, keys) = provider(json!({}), ok()).await;
    let (base, issuer) = provider(published(&keys_base), ok()).await;
    let reach: Reach = serde_json::from_value(json!({"base": base, "keys": keys_base})).unwrap();
    let reaches = BTreeMap::from([(GOOGLE.to_owned(), reach)]);
    let served = reached(reaches, &vault().await, &FakeClock::default()).await;
    (served, issuer, keys)
}

/// The paths `fake` received, in order.
pub fn paths(fake: &Fake) -> Vec<String> {
    fake.seen().into_iter().map(|seen| seen.path).collect()
}

/// The code exchange of `project` with `ISSUER`, with the request `conductor` signed for it.
pub fn exchange(project: &str) -> Value {
    exchange_with(project, ISSUER)
}

/// The code exchange of `project` with `issuer`, with the request `conductor` signed for it.
pub fn exchange_with(project: &str, issuer: &str) -> Value {
    json!({
        "project_id": project,
        "issuer": issuer,
        "client_id": CLIENT,
        "code": "the-code",
        "verifier": "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
        "redirect_uri": "https://xor.acme.example/v1/sign-in/callback",
        "request": oidc_request(project, issuer)
    })
}

pub fn ok() -> (StatusCode, Value) {
    (StatusCode::OK, token_response())
}

#[tokio::test]
async fn only_conductor_s_key_opens_the_outbound_requests_before_anything_is_read() {
    let (base, fake) = provider(document(ISSUER), ok()).await;
    let reaches = BTreeMap::from([(ISSUER.to_owned(), Reach::Base(base))]);
    let egress = unkeyed(reaches, &vault().await, &FakeClock::default()).await;
    let asked = json!({"issuer": ISSUER, "kid": "one"});
    for (operation, body) in [
        (&PROVIDER, asked.clone()),
        (&TOKEN, exchange(PROJECT)),
        (&CALL_MODEL, json!({})),
    ] {
        for (key, status) in [
            (None, 401),
            (Some("nope"), 401),
            (Some(RECORD_KEY), 403),
            (Some(VAULT_KEY), 403),
        ] {
            let answer = egress
                .call_as(operation, &[], key, Some(&body))
                .await
                .unwrap();
            assert_eq!(answer.status, status, "{} with {key:?}", operation.path);
        }
    }
    assert!(fake.seen().is_empty());
    let answer = egress
        .call_as(&PROVIDER, &[], Some(OUTBOUND_KEY), Some(&asked))
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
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
    assert_eq!(provider["token_endpoint"], format!("{ISSUER}/token"));
    assert_eq!(provider["key_set"]["keys"][0]["kid"], "one");
    assert_eq!(
        paths(&fake),
        ["/dex/.well-known/openid-configuration", "/dex/keys"]
    );
}

#[tokio::test]
async fn a_provider_shaped_as_google_is_answered_only_its_key_set_from_its_keys_origin() {
    let (egress, issuer, keys) = google(google_document).await;
    for _ in 0..2 {
        let asked = json!({"issuer": GOOGLE, "kid": "one"});
        let answer = egress.call(&PROVIDER, &[], Some(&asked)).await.unwrap();
        assert_eq!(answer.status, 200);
        assert_eq!(
            answer.json::<Value>().unwrap(),
            json!({"key_set": key_set("one")})
        );
    }
    assert_eq!(paths(&issuer), ["/.well-known/openid-configuration"]);
    assert_eq!(paths(&keys), [GOOGLE_CERTS]);
}

#[tokio::test]
async fn an_issuer_not_configured_is_refused_as_declared() {
    let (egress, _) = one(document(ISSUER), ok()).await;
    let other = json!({"issuer": "https://other.example"});
    let answer = egress.call(&PROVIDER, &[], Some(&other)).await.unwrap();
    assert_eq!(answer.status, 404);
    let asked = exchange_with(PROJECT, "https://other.example");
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

/// A client assertion goes in the form in place of the client secret, with no `Authorization`,
/// and `vault`, which nothing reaches here, is never asked.
#[tokio::test]
async fn a_code_is_exchanged_with_a_client_assertion_as_declared_without_vault() {
    let (base, fake) = provider(document(ISSUER), ok()).await;
    let egress = egress(&[(ISSUER, &base)], NOWHERE, &FakeClock::default()).await;
    let mut asked = exchange(NO_SECRET);
    asked["client_assertion"] = "the.client.assertion".into();
    let answer = egress.call(&TOKEN, &[], Some(&asked)).await.unwrap();
    assert_eq!(answer.status, 200);
    assert_eq!(
        answer.json::<Value>().unwrap()["response"],
        token_response()
    );
    let posted = fake.seen().pop().unwrap();
    assert_eq!(posted.path, "/dex/token");
    assert_eq!(posted.authorization, None);
    let fields = form(&posted.body);
    assert_eq!(fields["client_id"], CLIENT);
    assert_eq!(
        fields["client_assertion_type"],
        "urn:ietf:params:oauth:client-assertion-type:jwt-bearer"
    );
    assert_eq!(fields["client_assertion"], "the.client.assertion");
    assert_eq!(fields["code_verifier"], asked["verifier"]);
    assert!(!fields.contains_key("client_secret"));
    asked["client_assertion"] = "a".repeat(4097).into();
    let long = egress.call(&TOKEN, &[], Some(&asked)).await.unwrap();
    assert_eq!(long.status, 400);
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
