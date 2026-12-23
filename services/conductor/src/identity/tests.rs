//! Identity against conductor's own migrations in PostgreSQL 18, through the platform API as
//! `conductor serve` serves it, with a fake of `egress` that also plays each OIDC provider: it
//! answers the key set of an RSA key made at test time, and hands out the ID tokens a test signs.
//! A fake of `vault` keeps its credential contract, and `governed` deploys versions, runs their tool
//! calls and records their calls through conductor's own APIs. An app trades its end users' ID
//! tokens for platform tokens in `exchange`, whose fake providers shaped as Google and as Apple sign
//! theirs with `jsonwebtoken`; every end user's call carries one. A governance client signs a
//! project admin in for a governance token in `clients`, has its acts performed in
//! `client_acts`, and calls from its own origin in `cross_origin`. A team project's admins sign in
//! at the team issuer, which the fake plays too, in `team` and `team_tokens`. Every answer
//! conductor gives is checked against its contract. Each attack the security zones name has its
//! own test, named as the attack, in `tokens`, `sign_in`, `sessions`, `acts`, `exchange`,
//! `end_users`, `apps`, `clients`, `client_acts`, `cross_origin`, `team` and `team_tokens`, and in
//! governance's, credentials' and the record's tests, which use this harness and `modelled`'s model
//! providers and agents.

mod acts;
mod apps;
mod client_acts;
pub mod clients;
mod cross_origin;
mod end_users;
pub mod exchange;
pub mod governed;
pub mod modelled;
mod sessions;
mod sign_in;
pub mod team;
mod team_tokens;
mod tokens;
pub mod vault;

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, OnceLock};

use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::{HeaderMap, Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use openidconnect::core::{CoreJwsSigningAlgorithm, CoreRsaPrivateSigningKey};
use openidconnect::{JsonWebKeyId, PrivateSigningKey};
use rsa::RsaPrivateKey;
use rsa::pkcs1::{EncodeRsaPrivateKey, LineEnding};
use rsa::rand_core::OsRng;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tower::ServiceExt;

use crate::callers::testing::keyed;
use crate::database::testing::{Database, database};
use crate::platform::Platform;
use crate::platform::testing::{ORIGIN, TEAM_CLIENT, TEAM_ISSUER, local, with};
use crate::tenancy::{PgTenancy, install};
use crate::vault::VaultApi;
use crate::{internal_api, platform_api};

use self::vault::{CONDUCTOR_KEY, Vault, fake_vault};

const PLATFORM: &str = "external/platform.openapi.json";
pub const GOVERNANCE: &str = "external/governance.openapi.json";
pub const ISSUER: &str = "https://accounts.acme.example";
pub const OTHER_ISSUER: &str = "https://login.acme.example";
pub const CLIENT: &str = "xor-acme";
const OTHER_CLIENT: &str = "xor-acme-login";
const RSA_BITS: usize = 2048;
/// How long a test's ID tokens stay valid.
const TOKEN_SECONDS: i64 = 600;

/// An RSA key a provider signs with, made for one test and never written anywhere.
pub struct Key {
    signing: CoreRsaPrivateSigningKey,
    /// Its public half, as a JWK.
    pub public: Value,
    pub kid: String,
}

impl Key {
    pub fn new(kid: &str) -> Self {
        let private = RsaPrivateKey::new(&mut OsRng, RSA_BITS).unwrap();
        let pem = private.to_pkcs1_pem(LineEnding::LF).unwrap();
        let signing =
            CoreRsaPrivateSigningKey::from_pem(&pem, Some(JsonWebKeyId::new(kid.to_owned())))
                .unwrap();
        let public = serde_json::to_value(signing.as_verification_key()).unwrap();
        Self {
            signing,
            public,
            kid: kid.to_owned(),
        }
    }

    /// `claims` signed with RS256 under this key's id.
    pub fn sign(&self, claims: &Value) -> String {
        let header = json!({"alg": "RS256", "typ": "JWT", "kid": self.kid});
        let signed = format!("{}.{}", encoded(&header), encoded(claims));
        let signature = self
            .signing
            .sign(
                &CoreJwsSigningAlgorithm::RsaSsaPkcs1V15Sha256,
                signed.as_bytes(),
            )
            .unwrap();
        format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature))
    }
}

pub fn encoded(value: &Value) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(value).unwrap())
}

/// What the fake of `egress` answers and what it was asked.
#[derive(Default)]
pub struct Provided {
    /// The key set each provider publishes.
    pub keys: Vec<Value>,
    /// The key set it answers once asked again for a key id it did not publish.
    pub rotated: Vec<Value>,
    /// The ID tokens the token endpoint hands out, in order.
    pub tokens: VecDeque<String>,
    /// The key ids it was asked for.
    pub asked_kids: Vec<Option<String>>,
    /// The token requests it received.
    pub exchanges: Vec<Value>,
    /// Whether it answers each provider as one it believes only for its key set: without an
    /// authorization endpoint.
    pub keys_only: bool,
    /// The other issuers it answers, each with its key set and whether it is believed only for it.
    pub others: HashMap<String, (Vec<Value>, bool)>,
}

/// Whether `keys` holds one whose key id is `kid`.
fn holds(keys: &[Value], kid: &str) -> bool {
    keys.iter().any(|key| key["kid"] == kid)
}

#[derive(Clone, Default)]
pub struct Egress(pub Arc<Mutex<Provided>>);

/// The provider `issuer` as `egress` answers it: the key set it holds, or, asked for a key id it
/// lacks, the one it fetched again; `None` when `egress` has no such issuer configured.
fn provided(provided: &Provided, issuer: &str, kid: Option<&str>) -> Option<(Vec<Value>, bool)> {
    if let Some((keys, keys_only)) = provided.others.get(issuer) {
        return Some((keys.clone(), *keys_only));
    }
    if ![ISSUER, OTHER_ISSUER, TEAM_ISSUER].contains(&issuer) {
        return None;
    }
    let keys = match kid {
        Some(kid) if !holds(&provided.keys, kid) => provided.rotated.clone(),
        _ => provided.keys.clone(),
    };
    Some((keys, provided.keys_only))
}

async fn provider(State(egress): State<Egress>, Json(asked): Json<Value>) -> Response {
    let issuer = asked["issuer"].as_str().unwrap_or_default().to_owned();
    let kid = asked["kid"].as_str().map(str::to_owned);
    let mut kept = egress.0.lock().unwrap();
    let Some((keys, keys_only)) = provided(&kept, &issuer, kid.as_deref()) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "not configured"})),
        )
            .into_response();
    };
    kept.asked_kids.push(kid);
    let mut answer = json!({"key_set": {"keys": keys}});
    if !keys_only {
        answer["authorization_endpoint"] = format!("{issuer}/authorize").into();
        answer["token_endpoint"] = format!("{issuer}/token").into();
    }
    Json(answer).into_response()
}

async fn token(State(egress): State<Egress>, Json(asked): Json<Value>) -> Response {
    let mut provided = egress.0.lock().unwrap();
    provided.exchanges.push(asked);
    match provided.tokens.pop_front() {
        Some(id_token) => Json(json!({"response": {
            "id_token": id_token, "access_token": "provider-access", "token_type": "Bearer"
        }}))
        .into_response(),
        None => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error": "refused"})),
        )
            .into_response(),
    }
}

/// The fake of `egress`, served on a free port; its base URL.
async fn fake_egress(egress: Egress) -> String {
    let router = Router::new()
        .route("/v1/oidc/provider", post(provider))
        .route("/v1/oidc/token", post(token))
        .with_state(egress);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{address}")
}

/// An answer of conductor, read whole.
pub struct Answer {
    pub status: u16,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    pub fn location(&self) -> &str {
        self.headers["location"].to_str().unwrap()
    }

    /// Every `Set-Cookie` it carries.
    pub fn cookies(&self) -> Vec<&str> {
        self.headers
            .get_all("set-cookie")
            .iter()
            .map(|value| value.to_str().unwrap())
            .collect()
    }

    /// The value it sets for the cookie `name`, when it sets one that is not a removal.
    pub fn cookie(&self, name: &str) -> Option<String> {
        self.cookies().into_iter().find_map(|set| {
            let value = set.strip_prefix(&format!("{name}="))?.split(';').next()?;
            (!value.is_empty()).then(|| value.to_owned())
        })
    }
}

/// A request to conductor's platform API, sent as a browser of `console` would.
pub struct Call<'a> {
    pub method: &'a str,
    /// As the contract names it.
    pub path: &'a str,
    pub values: Vec<String>,
    pub query: &'a str,
    pub cookie: Option<String>,
    pub origin: Option<&'a str>,
    pub content_type: Option<&'a str>,
    pub body: Option<String>,
    /// Sent as `Authorization: Bearer <credential>`.
    pub bearer: Option<String>,
    /// Sent as `Authorization` whole, in place of `bearer`.
    pub authorization: Option<String>,
}

impl<'a> Call<'a> {
    pub fn new(method: &'a str, path: &'a str, values: &[&str]) -> Self {
        Self {
            method,
            path,
            values: values.iter().map(|value| (*value).to_owned()).collect(),
            query: "",
            cookie: None,
            origin: None,
            content_type: None,
            body: None,
            bearer: None,
            authorization: None,
        }
    }

    /// With `body` as a form, from no browser.
    pub fn form(mut self, body: String) -> Self {
        self.content_type = Some("application/x-www-form-urlencoded");
        self.body = Some(body);
        self
    }

    /// As the end user whose platform token is `token`.
    pub fn with_token(mut self, token: &str) -> Self {
        self.bearer = Some(token.to_owned());
        self
    }

    /// With `body` as JSON, from no browser.
    pub fn json(mut self, body: &Value) -> Self {
        self.content_type = Some("application/json");
        self.body = Some(body.to_string());
        self
    }

    /// From the platform's own console, with `body` as JSON.
    pub fn console_json(mut self, body: &Value) -> Self {
        self.origin = Some(ORIGIN);
        self.content_type = Some("application/json");
        self.body = Some(body.to_string());
        self
    }

    pub fn with_cookie(mut self, cookie: Option<String>) -> Self {
        self.cookie = cookie;
        self
    }
}

/// The contract that declares `method path`: the governance API's, or else the platform API's.
pub fn contract_of(method: &str, path: &str) -> &'static str {
    static GOVERNED: OnceLock<Value> = OnceLock::new();
    let governed = GOVERNED.get_or_init(|| {
        let text = std::fs::read_to_string(schema::contracts().join(GOVERNANCE)).unwrap();
        serde_json::from_str(&text).unwrap()
    });
    let declared = governed["paths"][path].get(method.to_lowercase()).is_some();
    if declared { GOVERNANCE } else { PLATFORM }
}

/// `path` with each `{parameter}` replaced by the next of `values`.
fn fill(path: &str, values: &[String]) -> String {
    let mut filled = String::new();
    let mut values = values.iter();
    let mut rest = path;
    while let Some((before, after)) = rest.split_once('{') {
        filled.push_str(before);
        filled.push_str(values.next().map_or("", String::as_str));
        rest = after.split_once('}').map_or("", |(_, tail)| tail);
    }
    filled.push_str(rest);
    filled
}

/// A project of conductor with its fake `egress`, its project-admin invitation's token, and both
/// providers' client secrets stored.
pub struct Platformed {
    pub database: Database,
    pub router: Router,
    /// The internal APIs, for `sandbox` and `egress`.
    pub internal: Router,
    pub egress: Egress,
    pub vault: Vault,
    pub project: String,
    pub invitation: String,
    pub key: Key,
    pub operator: String,
    /// What the platform API is served with.
    pub platform: Platform,
    /// The app end users' tokens are traded through, once listed: its secret.
    pub app: Mutex<Option<String>>,
    /// Each end user's platform token, by subject, once traded.
    pub tokens: Mutex<HashMap<String, String>>,
}

pub async fn platformed() -> Platformed {
    platformed_with(|platform| platform).await
}

/// As `platformed`, with conductor as `change` makes it.
pub async fn platformed_with(change: impl FnOnce(Platform) -> Platform) -> Platformed {
    let database = database().await;
    let egress = Egress::default();
    let key = Key::new("2026-12-key");
    egress.0.lock().unwrap().keys.push(key.public.clone());
    let base = fake_egress(egress.clone()).await;
    let vault = Vault::default();
    let vault_api = VaultApi::new(local(&fake_vault(vault.clone()).await), CONDUCTOR_KEY);
    let platform = change(with(&database.app, Some(vault_api), Some(&base)));
    let router = platform_api(platform.clone());
    let internal = keyed(internal_api(platform.clone()));
    let operator = install(&PgTenancy::new(database.app.clone()))
        .await
        .unwrap()
        .unwrap();
    let (project, invitation) = project(&router, &operator, "acme-notes").await;
    stored(&database, &project).await;
    Platformed {
        database,
        router,
        internal,
        egress,
        vault,
        project,
        invitation,
        key,
        operator,
        platform,
        app: Mutex::default(),
        tokens: Mutex::default(),
    }
}

/// A new project made through the operation API by `operator`, and its invitation's token.
pub async fn project(router: &Router, operator: &str, name: &str) -> (String, String) {
    let new = json!({"name": name, "oidc": [
        {"issuer": ISSUER, "client_id": CLIENT},
        {"issuer": OTHER_ISSUER, "client_id": OTHER_CLIENT}
    ]});
    let request = Request::post("/v1/projects")
        .header("authorization", format!("Bearer {operator}"))
        .header("content-type", "application/json")
        .body(Body::from(new.to_string()))
        .unwrap();
    let answer = router.clone().oneshot(request).await.unwrap();
    let bytes = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    let made: Value = serde_json::from_slice(&bytes).unwrap();
    let project = made["id"].as_str().unwrap().to_owned();
    let invitation = made["invitation"].as_str().unwrap();
    let token = invitation.rsplit('/').next().unwrap().to_owned();
    (project, token)
}

/// Marks both providers' client secrets stored, as the superuser, as `vault` would have.
pub async fn stored(database: &Database, project: &str) {
    sqlx::query(
        "UPDATE trusted_provider SET client_secret_stored = true WHERE project_id = $1::uuid",
    )
    .bind(project)
    .execute(&database.admin)
    .await
    .unwrap();
}

/// A sign-in under way: its cookie, and the state and nonce the provider got.
pub struct Started {
    pub cookie: String,
    pub state: String,
    pub nonce: String,
    pub url: String,
}

/// The value of `name` in `url`'s query.
pub fn query_value(url: &str, name: &str) -> Option<String> {
    link::Url::parse(url)
        .unwrap()
        .query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

impl Platformed {
    /// Sends `call` and checks its answer against the contract that declares its operation.
    pub async fn send(&self, call: Call<'_>) -> Answer {
        let contract = contract_of(call.method, call.path);
        self.send_to(&self.router, contract, call).await
    }

    /// Sends `call` to `router` and checks its answer against `contract`.
    pub async fn send_to(&self, router: &Router, contract: &str, call: Call<'_>) -> Answer {
        let path = format!("{}{}", fill(call.path, &call.values), call.query);
        let mut request = Request::builder().method(call.method).uri(path);
        let bearer = call.bearer.map(|credential| format!("Bearer {credential}"));
        if let Some(authorization) = call.authorization.or(bearer) {
            request = request.header("authorization", authorization);
        }
        for (name, value) in [
            ("cookie", call.cookie.as_deref()),
            ("origin", call.origin),
            ("content-type", call.content_type),
        ] {
            if let Some(value) = value {
                request = request.header(name, value);
            }
        }
        let body = call.body.map_or_else(Body::empty, Body::from);
        let answer = router
            .clone()
            .oneshot(request.body(body).unwrap())
            .await
            .unwrap();
        let status = answer.status().as_u16();
        let headers = answer.headers().clone();
        let body = to_bytes(answer.into_body(), usize::MAX)
            .await
            .unwrap()
            .to_vec();
        schema::declared(contract, call.method, call.path, status, &body).unwrap();
        Answer {
            status,
            headers,
            body,
        }
    }

    /// Starts a sign-in to `project` at `issuer`, redeeming `invitation` when given.
    pub async fn start_at(&self, project: &str, issuer: &str, invitation: Option<&str>) -> Answer {
        let mut body = json!({"issuer": issuer});
        if let Some(token) = invitation {
            body["invitation"] = json!(token);
        }
        let path = "/v1/projects/{project_id}/sign-in";
        self.send(Call::new("POST", path, &[project]).console_json(&body))
            .await
    }

    /// A started sign-in to this project at `issuer`.
    pub async fn start(&self, issuer: &str, invitation: Option<&str>) -> Started {
        let answer = self.start_at(&self.project, issuer, invitation).await;
        assert_eq!(
            answer.status,
            200,
            "{}",
            String::from_utf8_lossy(&answer.body)
        );
        started(&answer)
    }

    /// The provider's return to the callback with `state`, from a browser holding `cookie`.
    pub async fn callback(&self, cookie: Option<String>, state: &str) -> Answer {
        let query = format!("?state={state}&code=provider-code");
        let call = Call {
            query: &query,
            ..Call::new("GET", "/v1/sign-in/callback", &[]).with_cookie(cookie)
        };
        self.send(call).await
    }

    /// The claims of an ID token from `issuer` for `subject`, for the sign-in that sent `nonce`.
    pub async fn claims(&self, issuer: &str, subject: &str, nonce: &str) -> Value {
        let now = self.now().await;
        let audience = match issuer {
            ISSUER => CLIENT,
            TEAM_ISSUER => TEAM_CLIENT,
            _ => OTHER_CLIENT,
        };
        json!({
            "iss": issuer, "aud": audience, "sub": subject, "nonce": nonce,
            "iat": now, "exp": now + TOKEN_SECONDS, "auth_time": now
        })
    }

    /// The database's clock, which acts' times are compared with, in seconds since the epoch.
    pub async fn now(&self) -> i64 {
        sqlx::query_scalar("SELECT floor(extract(epoch FROM now()))::bigint")
            .fetch_one(&self.database.admin)
            .await
            .unwrap()
    }

    /// The provider hands out `id_token` at the next exchange.
    pub fn hands_out(&self, id_token: String) {
        self.egress.0.lock().unwrap().tokens.push_back(id_token);
    }

    /// A completed sign-in of `subject` at `issuer`: the callback's answer.
    pub async fn sign_in(&self, issuer: &str, subject: &str, invitation: Option<&str>) -> Answer {
        let started = self.start(issuer, invitation).await;
        let claims = self.claims(issuer, subject, &started.nonce).await;
        self.hands_out(self.key.sign(&claims));
        self.callback(Some(started.cookie), &started.state).await
    }

    /// The session cookie of a project admin who redeemed the project's invitation.
    pub async fn admin(&self, subject: &str) -> String {
        let answer = self
            .sign_in(ISSUER, subject, Some(&self.invitation.clone()))
            .await;
        assert_eq!(answer.location(), format!("/console/{}/", self.project));
        session_cookie(&answer).unwrap()
    }

    /// The answer of the session route for a browser holding `cookie`.
    pub async fn session(&self, project: &str, cookie: Option<String>) -> Answer {
        let path = "/v1/projects/{project_id}/session";
        self.send(Call::new("GET", path, &[project]).with_cookie(cookie))
            .await
    }

    /// How many rows `table` holds, as the superuser sees them.
    pub async fn count(&self, table: &str) -> i64 {
        let query = match table {
            "person" => "SELECT count(*) FROM person",
            "project_admin" => "SELECT count(*) FROM project_admin",
            "console_session" => "SELECT count(*) FROM console_session",
            "claimed_admin" => "SELECT count(*) FROM claimed_admin",
            _ => "SELECT count(*) FROM record_entry WHERE kind = 'sign_in.refused'",
        };
        sqlx::query_scalar(query)
            .fetch_one(&self.database.admin)
            .await
            .unwrap()
    }
}

/// The sign-in an answer started.
pub fn started(answer: &Answer) -> Started {
    let url = answer.json()["authorization_url"]
        .as_str()
        .unwrap()
        .to_owned();
    Started {
        cookie: format!(
            "__Host-xor_sign_in={}",
            answer.cookie("__Host-xor_sign_in").unwrap()
        ),
        state: query_value(&url, "state").unwrap(),
        nonce: query_value(&url, "nonce").unwrap(),
        url,
    }
}

/// The session cookie a callback's answer set, as a browser sends it back.
pub fn session_cookie(answer: &Answer) -> Option<String> {
    answer
        .cookie("__Host-xor_session")
        .map(|value| format!("__Host-xor_session={value}"))
}
