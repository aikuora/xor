//! The issuer through both of its ports, as `egress`, a browser and a test reach them: discovery and
//! the key set, a sign-in with no password by `login_hint`, the code's trade with the engine's
//! assertion for an RS256 ID token naming the person's projects, and every refusal.

use std::sync::Arc;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode, decode_header};
use serde_json::{Value, json};
use tower::ServiceExt as _;

use crate::assertion::testing::EngineKey;
use crate::provider::encoded;
use crate::{Issuer, Settings, control, provider, unix_now};

const ISSUER: &str = "http://localhost:4100";
const TOKEN_ENDPOINT: &str = "http://localhost:4100/token";
const CLIENT: &str = "xor";
const REDIRECT: &str = "http://localhost:8080/v1/sign-in/callback";
/// RFC 7636's own verifier, and its S256 challenge (appendix B).
const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
const MEMBER: &str = "ada";
const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

/// An answer, read whole.
struct Answer {
    status: StatusCode,
    location: Option<String>,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    /// The value of `name` in the query of where it sends the browser.
    fn back(&self, name: &str) -> Option<String> {
        let (_, query) = self.location.as_deref()?.split_once('?')?;
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then(|| value.to_owned())
        })
    }
}

/// The issuer, and the engine whose assertions it takes.
struct Started {
    issuer: Arc<Issuer>,
    engine: EngineKey,
    /// The assertions made so far, so each gets an id of its own.
    made: std::sync::atomic::AtomicU32,
}

fn started() -> Started {
    let engine = EngineKey::new();
    let settings = Settings {
        issuer: ISSUER.to_owned(),
        client_id: CLIENT.to_owned(),
        engine_key: engine.public.clone(),
    };
    Started {
        issuer: Arc::new(Issuer::new(&settings).unwrap()),
        engine,
        made: std::sync::atomic::AtomicU32::default(),
    }
}

/// `pairs` as a form or a query.
fn form(pairs: &[(&str, &str)]) -> String {
    let pairs: Vec<String> = pairs
        .iter()
        .map(|(name, value)| format!("{name}={}", encoded(value)))
        .collect();
    pairs.join("&")
}

async fn send(router: Router, request: Request<Body>) -> Answer {
    let answer = router.oneshot(request).await.unwrap();
    let status = answer.status();
    let location = answer
        .headers()
        .get("location")
        .map(|value| value.to_str().unwrap().to_owned());
    let body = to_bytes(answer.into_body(), usize::MAX)
        .await
        .unwrap()
        .to_vec();
    Answer {
        status,
        location,
        body,
    }
}

impl Started {
    async fn get(&self, path: &str) -> Answer {
        let request = Request::get(path).body(Body::empty()).unwrap();
        send(provider::router(Arc::clone(&self.issuer)), request).await
    }

    /// Sets `subject` on the control port with `body`.
    async fn set(&self, subject: &str, body: &Value) -> StatusCode {
        let request = Request::put(format!("/people/{subject}"))
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        send(control::router(Arc::clone(&self.issuer)), request)
            .await
            .status
    }

    /// The authorization request of the engine's sign-in of `subject`, with `extra` pairs in place
    /// of those of the same names.
    async fn authorize(&self, subject: &str, extra: &[(&str, &str)]) -> Answer {
        let mut pairs = vec![
            ("client_id", CLIENT),
            ("redirect_uri", REDIRECT),
            ("response_type", "code"),
            ("scope", "openid"),
            ("state", "st-1"),
            ("nonce", "n-1"),
            ("code_challenge", CHALLENGE),
            ("code_challenge_method", "S256"),
            ("login_hint", subject),
        ];
        pairs.retain(|(name, _)| extra.iter().all(|(other, _)| other != name));
        pairs.extend_from_slice(extra);
        self.get(&format!("/authorize?{}", form(&pairs))).await
    }

    /// A code given to `subject`'s sign-in with `extra` pairs.
    async fn code(&self, subject: &str, extra: &[(&str, &str)]) -> String {
        let answer = self.authorize(subject, extra).await;
        assert_eq!(answer.status, StatusCode::SEE_OTHER);
        answer.back("code").unwrap()
    }

    /// A new assertion of the engine for this token endpoint.
    fn assertion(&self) -> String {
        let made = self.made.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let jti = format!("assertion-{made}");
        self.engine
            .assertion((CLIENT, TOKEN_ENDPOINT), &jti, unix_now())
    }

    /// The token endpoint's answer to `fields`, with `authorization` when given.
    async fn token(&self, fields: &[(&str, &str)], authorization: Option<&str>) -> Answer {
        let mut request =
            Request::post("/token").header("content-type", "application/x-www-form-urlencoded");
        if let Some(authorization) = authorization {
            request = request.header("authorization", authorization);
        }
        let request = request.body(Body::from(form(fields))).unwrap();
        send(provider::router(Arc::clone(&self.issuer)), request).await
    }

    /// The trade of `code` as the engine makes it, with `verifier`.
    async fn trade(&self, code: &str, verifier: &str) -> Answer {
        let assertion = self.assertion();
        self.token(&traded(code, verifier, &assertion), None).await
    }

    /// The claims of `id_token`, checked against the key set the issuer publishes.
    async fn verified(&self, id_token: &str) -> Value {
        let keys: JwkSet = serde_json::from_slice(&self.get("/keys").await.body).unwrap();
        let header = decode_header(id_token).unwrap();
        assert_eq!(header.alg, Algorithm::RS256);
        let key = keys.find(header.kid.as_deref().unwrap()).unwrap();
        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[CLIENT]);
        validation.set_issuer(&[ISSUER]);
        let key = DecodingKey::from_jwk(key).unwrap();
        decode::<Value>(id_token, &key, &validation).unwrap().claims
    }
}

/// The fields of the engine's trade of `code` with `verifier` and `assertion`.
fn traded<'a>(code: &'a str, verifier: &'a str, assertion: &'a str) -> Vec<(&'a str, &'a str)> {
    vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", REDIRECT),
        ("code_verifier", verifier),
        ("client_id", CLIENT),
        (
            "client_assertion_type",
            "urn:ietf:params:oauth:client-assertion-type:jwt-bearer",
        ),
        ("client_assertion", assertion),
    ]
}

#[tokio::test]
async fn its_discovery_names_its_endpoints_at_the_issuer_and_takes_only_private_key_jwt() {
    let issuer = started();
    let document = issuer.get("/.well-known/openid-configuration").await.json();
    assert_eq!(document["issuer"], ISSUER);
    assert_eq!(
        document["authorization_endpoint"],
        format!("{ISSUER}/authorize")
    );
    assert_eq!(document["token_endpoint"], TOKEN_ENDPOINT);
    assert_eq!(document["jwks_uri"], format!("{ISSUER}/keys"));
    assert_eq!(
        document["token_endpoint_auth_methods_supported"],
        json!(["private_key_jwt"])
    );
    assert_eq!(
        document["id_token_signing_alg_values_supported"],
        json!(["RS256"])
    );
    assert_eq!(
        document["code_challenge_methods_supported"],
        json!(["S256"])
    );
    let keys = issuer.get("/keys").await.json();
    let key = &keys["keys"].as_array().unwrap()[..];
    assert_eq!(
        (key.len(), &key[0]["kty"], &key[0]["alg"]),
        (1, &json!("RSA"), &json!("RS256"))
    );
    assert!(key[0].get("d").is_none());
}

#[tokio::test]
async fn a_person_signs_in_without_a_password_and_trades_their_code_for_an_id_token_naming_their_projects()
 {
    let issuer = started();
    assert_eq!(
        issuer.set(MEMBER, &json!({"projects": [PROJECT]})).await,
        StatusCode::NO_CONTENT
    );
    let answer = issuer.authorize(MEMBER, &[]).await;
    assert_eq!(answer.status, StatusCode::SEE_OTHER);
    assert!(
        answer
            .location
            .as_deref()
            .unwrap()
            .starts_with(&format!("{REDIRECT}?code="))
    );
    assert_eq!(answer.back("state").as_deref(), Some("st-1"));
    let traded = issuer.trade(&answer.back("code").unwrap(), VERIFIER).await;
    assert_eq!(
        traded.status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&traded.body)
    );
    let body = traded.json();
    assert_eq!(body["token_type"], "Bearer");
    assert!(body.get("refresh_token").is_none());
    let claims = issuer.verified(body["id_token"].as_str().unwrap()).await;
    assert_eq!(
        (&claims["sub"], &claims["azp"], &claims["nonce"]),
        (&json!(MEMBER), &json!(CLIENT), &json!("n-1"))
    );
    assert_eq!(claims["xor_project_admin"], json!([PROJECT]));
    let at = claims["iat"].as_i64().unwrap();
    assert_eq!(claims["exp"].as_i64().unwrap() - at, 300);
    assert!(claims["auth_time"].as_i64().unwrap() <= at);
}

#[tokio::test]
async fn someone_unknown_or_disabled_is_sent_back_with_access_denied() {
    let issuer = started();
    issuer
        .set("gone", &json!({"projects": [PROJECT], "disabled": true}))
        .await;
    for subject in ["stranger", "gone", ""] {
        let answer = issuer.authorize(subject, &[]).await;
        assert_eq!(answer.status, StatusCode::SEE_OTHER, "{subject}");
        assert_eq!(answer.back("error").as_deref(), Some("access_denied"));
        assert_eq!(answer.back("state").as_deref(), Some("st-1"));
        assert_eq!(answer.back("code"), None);
    }
}

#[tokio::test]
async fn a_sign_in_without_s256_pkce_or_of_another_client_is_refused() {
    let issuer = started();
    issuer.set(MEMBER, &json!({"projects": []})).await;
    let plain = issuer
        .authorize(MEMBER, &[("code_challenge_method", "plain")])
        .await;
    assert_eq!(plain.back("error").as_deref(), Some("invalid_request"));
    let request = form(&[
        ("client_id", CLIENT),
        ("redirect_uri", REDIRECT),
        ("login_hint", MEMBER),
    ]);
    let unchallenged = issuer
        .get(&format!("/authorize?response_type=code&{request}"))
        .await;
    assert_eq!(
        unchallenged.back("error").as_deref(),
        Some("invalid_request")
    );
    for (name, value) in [("client_id", "another"), ("redirect_uri", "not-a-url")] {
        let refused = issuer.authorize(MEMBER, &[(name, value)]).await;
        assert_eq!(
            (refused.status, refused.location),
            (StatusCode::BAD_REQUEST, None)
        );
    }
}

#[tokio::test]
async fn prompt_login_or_max_age_zero_authenticates_the_person_again() {
    let issuer = started();
    issuer.set(MEMBER, &json!({"projects": [PROJECT]})).await;
    issuer.code(MEMBER, &[]).await;
    let long_ago = unix_now() - 3600;
    let auth_time = |extra: &'static [(&'static str, &'static str)]| {
        let issuer = &issuer;
        async move {
            issuer.issuer.people.authenticated(MEMBER, long_ago);
            let code = issuer.code(MEMBER, extra).await;
            let id_token = issuer.trade(&code, VERIFIER).await.json()["id_token"].clone();
            issuer.verified(id_token.as_str().unwrap()).await["auth_time"]
                .as_i64()
                .unwrap()
        }
    };
    assert_eq!(
        auth_time(&[]).await,
        long_ago,
        "no new authentication asked"
    );
    assert!(auth_time(&[("prompt", "login")]).await > long_ago);
    assert!(auth_time(&[("max_age", "0")]).await > long_ago);
}

#[tokio::test]
async fn the_token_endpoint_takes_only_the_engines_assertion() {
    let issuer = started();
    issuer.set(MEMBER, &json!({"projects": [PROJECT]})).await;
    let code = issuer.code(MEMBER, &[]).await;
    let assertion = issuer.assertion();
    let other = EngineKey::new().assertion((CLIENT, TOKEN_ENDPOINT), "other", unix_now());
    let fields = traded(&code, VERIFIER, &assertion);
    let without: Vec<_> = fields[..5].to_vec();
    let mut with_secret = fields.clone();
    with_secret.push(("client_secret", "a-secret"));
    let mut another_client = fields.clone();
    another_client[4] = ("client_id", "xor-other");
    let forged = traded(&code, VERIFIER, &other);
    let refusals = [
        (without, None),
        (with_secret, None),
        (another_client, None),
        (forged, None),
        (fields.clone(), Some("Basic eG9yOnNlY3JldA==")),
    ];
    for (asked, authorization) in refusals {
        let refused = issuer.token(&asked, authorization).await;
        assert_eq!(refused.status, StatusCode::UNAUTHORIZED);
        assert_eq!(refused.json(), json!({"error": "invalid_client"}));
    }
    // The code is still there for the engine; its assertion is taken once.
    let fresh = traded(&code, VERIFIER, &assertion);
    assert_eq!(issuer.token(&fresh, None).await.status, StatusCode::OK);
    let again = issuer.code(MEMBER, &[]).await;
    let replayed = traded(&again, VERIFIER, &assertion);
    assert_eq!(
        issuer.token(&replayed, None).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_code_trades_once_with_its_verifier_and_address_while_its_person_still_signs_in() {
    let issuer = started();
    issuer.set(MEMBER, &json!({"projects": [PROJECT]})).await;
    let invalid = |answer: Answer| {
        assert_eq!(answer.status, StatusCode::BAD_REQUEST);
        assert_eq!(answer.json(), json!({"error": "invalid_grant"}));
    };
    let wrong = "a-verifier-of-another-sign-in-0123456789abcdefgh";
    invalid(issuer.trade(&issuer.code(MEMBER, &[]).await, wrong).await);
    let code = issuer.code(MEMBER, &[]).await;
    let assertion = issuer.assertion();
    let mut elsewhere = traded(&code, VERIFIER, &assertion);
    elsewhere[2] = ("redirect_uri", "http://localhost:8080/elsewhere");
    invalid(issuer.token(&elsewhere, None).await);
    let code = issuer.code(MEMBER, &[]).await;
    assert_eq!(issuer.trade(&code, VERIFIER).await.status, StatusCode::OK);
    invalid(issuer.trade(&code, VERIFIER).await);
    // Disabled once the code was given: the trade gives them nothing.
    let code = issuer.code(MEMBER, &[]).await;
    issuer
        .set(MEMBER, &json!({"projects": [PROJECT], "disabled": true}))
        .await;
    invalid(issuer.trade(&code, VERIFIER).await);
}

#[tokio::test]
async fn the_control_port_takes_only_a_person() {
    let issuer = started();
    let control = |request| send(control::router(Arc::clone(&issuer.issuer)), request);
    let ready = control(Request::get("/ready").body(Body::empty()).unwrap()).await;
    assert_eq!(
        (ready.status, ready.body.as_slice()),
        (StatusCode::OK, b"ready".as_slice())
    );
    let unknown = json!({"projects": [], "admin": true});
    assert_eq!(
        issuer.set(MEMBER, &unknown).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let many: Vec<String> = (0..1025).map(|n| n.to_string()).collect();
    let crowded = json!({"projects": many});
    assert_eq!(
        issuer.set(MEMBER, &crowded).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let long = "s".repeat(256);
    assert_eq!(
        issuer.set(&long, &json!({"projects": []})).await,
        StatusCode::BAD_REQUEST
    );
}
