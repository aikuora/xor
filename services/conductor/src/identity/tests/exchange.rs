//! The token exchange: an app the project lists trades its end user's ID token, with its HTTP
//! Basic, for a platform token of their person (RFC 8693), signs them out (RFC 7009), and anyone
//! reads the keys that check platform tokens. Every refused ID token is `invalid_grant`, saying no
//! more. Two fake providers sign their tokens with `jsonwebtoken`: one shaped as Google, believed
//! only for its key set, and one whose tokens carry Apple's claims as strings.

use axum::body::Body;
use axum::http::Request;
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use jsonwebtoken::jwk::{Jwk, ThumbprintHash};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::identity::testing::ProviderKey;
use crate::platform::testing::ORIGIN;

use super::{Answer, CLIENT, Call, ISSUER, Key, OTHER_ISSUER, Platformed, encoded, platformed};

/// The app end users' tokens are traded through, at `ISSUER`.
pub const APP: &str = "notes-web";
/// The end user every test trades a token for, unless it names another.
pub const END_USER: &str = "108236495571";
pub const TOKEN: &str = "/v1/projects/{project_id}/token";
pub const REVOKE: &str = "/v1/projects/{project_id}/token/revoke";
pub const KEYS: &str = "/v1/token/keys";
const GRANT: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
const ID_TOKEN: &str = "urn:ietf:params:oauth:token-type:id_token";
const ACCESS_TOKEN: &str = "urn:ietf:params:oauth:token-type:access_token";
/// The issuer shaped as Google, its key set at another origin, and Google's bare spelling of it.
const GOOGLE: &str = "https://accounts.google.com";
const BARE_GOOGLE: &str = "accounts.google.com";
const GOOGLE_APP: &str = "1084-notes.apps.googleusercontent.com";
/// The issuer whose tokens carry Apple's claims.
const APPLE: &str = "https://appleid.apple.com";
const APPLE_APP: &str = "example.notes.web";
/// How long a test's ID tokens stay valid: longer than a platform token lasts.
const ID_TOKEN_SECONDS: i64 = 3600;

/// `pairs` written as a form.
pub fn form(pairs: &[(&str, &str)]) -> String {
    let mut url = link::Url::parse("http://form.example/").unwrap();
    url.query_pairs_mut().extend_pairs(pairs);
    url.query().unwrap_or_default().to_owned()
}

/// The HTTP Basic of `client_id` and `secret`, each form-encoded first (RFC 6749, section 2.3.1).
pub fn basic(client_id: &str, secret: &str) -> String {
    let encoded = |text: &str| form(&[("", text)])[1..].to_owned();
    let pair = format!("{}:{}", encoded(client_id), encoded(secret));
    format!("Basic {}", STANDARD.encode(pair))
}

/// The exchange's form for `id_token`.
pub fn trading(id_token: &str) -> String {
    form(&[
        ("grant_type", GRANT),
        ("subject_token", id_token),
        ("subject_token_type", ID_TOKEN),
    ])
}

/// The exchange's form for `id_token`, as the exchange reads its fields.
pub fn trading_fields(id_token: &str) -> Vec<(String, String)> {
    [
        ("grant_type", GRANT),
        ("subject_token", id_token),
        ("subject_token_type", ID_TOKEN),
    ]
    .map(|(name, value)| (name.to_owned(), value.to_owned()))
    .to_vec()
}

/// `token`'s part `index`, read as JSON.
pub fn part(token: &str, index: usize) -> Value {
    let part = token.split('.').nth(index).unwrap();
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap()
}

impl Platformed {
    /// Lists `client_id` at `issuer` in `project`, as the superuser would, added by a person of its
    /// own, with a random secret kept as its SHA-256: the secret.
    pub async fn listed_in(&self, project: &str, (issuer, client_id): (&str, &str)) -> String {
        sqlx::query_scalar(
            "WITH adder AS (
                 INSERT INTO person (project_id, issuer, subject) VALUES ($1::uuid, $2, 'app-adder')
                 ON CONFLICT (project_id, issuer, subject) DO UPDATE SET subject = 'app-adder'
                 RETURNING id),
             secret AS (SELECT gen_random_uuid()::text AS value)
             INSERT INTO app_client (project_id, issuer, client_id, secret_hash, added_by)
             SELECT $1::uuid, $2, $3, sha256(convert_to(secret.value, 'UTF8')), adder.id
             FROM adder, secret
             RETURNING (SELECT value FROM secret)",
        )
        .bind(project)
        .bind(issuer)
        .bind(client_id)
        .fetch_one(&self.database.admin)
        .await
        .unwrap()
    }

    /// The secret of `APP`, listed at `ISSUER` in this project the first time.
    pub async fn app_secret(&self) -> String {
        if let Some(secret) = self.app.lock().unwrap().clone() {
            return secret;
        }
        let secret = self.listed_in(&self.project, (ISSUER, APP)).await;
        *self.app.lock().unwrap() = Some(secret.clone());
        secret
    }

    /// The claims of an ID token `ISSUER` made for `APP` about `subject`, issued now.
    pub async fn id_claims(&self, subject: &str) -> Value {
        let now = self.now().await;
        json!({
            "iss": ISSUER, "aud": APP, "sub": subject,
            "iat": now, "exp": now + ID_TOKEN_SECONDS
        })
    }

    /// The exchange's answer in `project` for the form `body`, with `authorization` as the app's
    /// HTTP Basic.
    pub async fn exchange_in(
        &self,
        project: &str,
        authorization: Option<String>,
        body: String,
    ) -> Answer {
        let call = Call {
            authorization,
            ..Call::new("POST", TOKEN, &[project]).form(body)
        };
        self.send(call).await
    }

    /// The exchange's answer for `id_token`, traded through `APP` with its secret.
    pub async fn trade(&self, id_token: &str) -> Answer {
        let app = basic(APP, &self.app_secret().await);
        self.exchange_in(&self.project, Some(app), trading(id_token))
            .await
    }

    /// The revocation's answer for `token`, with `APP`'s secret.
    pub async fn revoke_token(&self, token: &str) -> Answer {
        let call = Call {
            authorization: Some(basic(APP, &self.app_secret().await)),
            ..Call::new("POST", REVOKE, &[&self.project]).form(form(&[("token", token)]))
        };
        self.send(call).await
    }

    /// A fresh platform token of `subject` at `ISSUER`, traded through `APP`.
    pub async fn fresh_token(&self, subject: &str) -> String {
        let id_token = self.key.sign(&self.id_claims(subject).await);
        let answer = self.trade(&id_token).await;
        assert_eq!(
            answer.status,
            200,
            "{}",
            String::from_utf8_lossy(&answer.body)
        );
        answer.json()["access_token"].as_str().unwrap().to_owned()
    }

    /// A platform token of `subject` at `ISSUER`, traded through `APP` once per subject.
    pub async fn end_user(&self, subject: &str) -> String {
        if let Some(token) = self.tokens.lock().unwrap().get(subject).cloned() {
            return token;
        }
        let token = self.fresh_token(subject).await;
        self.tokens
            .lock()
            .unwrap()
            .insert(subject.to_owned(), token.clone());
        token
    }

    /// A platform token of `subject` at `ISSUER` in `project`, traded through `client_id`, which
    /// the project lists from now on.
    pub async fn end_user_in(&self, project: &str, (client_id, subject): (&str, &str)) -> String {
        let secret = self.listed_in(project, (ISSUER, client_id)).await;
        let mut claims = self.id_claims(subject).await;
        claims["aud"] = json!(client_id);
        let app = Some(basic(client_id, &secret));
        let answer = self
            .exchange_in(project, app, trading(&self.key.sign(&claims)))
            .await;
        assert_eq!(answer.status, 200);
        answer.json()["access_token"].as_str().unwrap().to_owned()
    }

    /// A new project trusting only `issuer`, with `client` as its platform client there: its id.
    pub async fn project_trusting(&self, name: &str, (issuer, client): (&str, &str)) -> String {
        let new = json!({"name": name, "oidc": [{"issuer": issuer, "client_id": client}]});
        let request = Request::post("/v1/projects")
            .header("authorization", format!("Bearer {}", self.operator))
            .header("content-type", "application/json")
            .body(Body::from(new.to_string()))
            .unwrap();
        let answer = self.router.clone().oneshot(request).await.unwrap();
        let bytes = axum::body::to_bytes(answer.into_body(), usize::MAX)
            .await
            .unwrap();
        let made: Value = serde_json::from_slice(&bytes).unwrap();
        made["id"].as_str().unwrap().to_owned()
    }

    /// The id of the person `subject` of `issuer`, in any project, if one is kept.
    pub async fn person_of(&self, issuer: &str, subject: &str) -> Option<String> {
        sqlx::query_scalar("SELECT id::text FROM person WHERE issuer = $1 AND subject = $2")
            .bind(issuer)
            .bind(subject)
            .fetch_optional(&self.database.admin)
            .await
            .unwrap()
    }
}

/// That `answer` refused the exchange with `error`, which no cache keeps.
fn refused_as(answer: &Answer, status: u16, error: &str) {
    assert_eq!(
        (answer.status, answer.json()["error"].clone()),
        (status, json!(error)),
        "{}",
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(answer.headers["cache-control"], "no-store");
}

/// That `answer` refused the ID token, saying no more than `invalid_grant`.
fn refused_grant(answer: &Answer) {
    refused_as(answer, 400, "invalid_grant");
    assert_eq!(answer.json(), json!({"error": "invalid_grant"}));
}

#[tokio::test]
async fn an_app_trades_its_end_users_id_token_for_a_platform_token_of_their_person_in_postgres() {
    let platform = platformed().await;
    let claims = platform.id_claims(END_USER).await;
    let answer = platform.trade(&platform.key.sign(&claims)).await;
    assert_eq!(answer.status, 200);
    assert_eq!(answer.headers["cache-control"], "no-store");
    let issued = answer.json();
    assert_eq!(
        (&issued["issued_token_type"], &issued["token_type"]),
        (&json!(ACCESS_TOKEN), &json!("Bearer"))
    );
    let expires_in = issued["expires_in"].as_i64().unwrap();
    assert!((899..=900).contains(&expires_in), "{expires_in}");
    let token = issued["access_token"].as_str().unwrap();
    let header = part(token, 0);
    assert_eq!(
        (&header["alg"], &header["typ"]),
        (&json!("EdDSA"), &json!("at+jwt"))
    );
    let person = platform.person_of(ISSUER, END_USER).await.unwrap();
    let body = part(token, 1);
    let audience = format!("{ORIGIN}/v1/projects/{}", platform.project);
    assert_eq!(
        (&body["iss"], &body["aud"], &body["sub"], &body["client_id"]),
        (
            &json!(ORIGIN),
            &json!(audience),
            &json!(person),
            &json!(APP)
        )
    );
    assert_eq!(
        body["exp"].as_i64().unwrap() - body["iat"].as_i64().unwrap(),
        900
    );
    let again = platform.trade(&platform.key.sign(&claims)).await;
    assert_eq!(again.status, 200);
    let people: i64 = sqlx::query_scalar("SELECT count(*) FROM person WHERE subject = $1")
        .bind(END_USER)
        .fetch_one(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(
        people, 1,
        "the same subject at the same issuer is one person"
    );
}

#[tokio::test]
async fn a_platform_token_never_lasts_past_the_id_token_it_was_traded_for_in_postgres() {
    let platform = platformed().await;
    let mut claims = platform.id_claims(END_USER).await;
    claims["exp"] = json!(claims["iat"].as_i64().unwrap() + 120);
    let answer = platform.trade(&platform.key.sign(&claims)).await;
    let token = answer.json()["access_token"].as_str().unwrap().to_owned();
    assert_eq!(part(&token, 1)["exp"], claims["exp"]);
    let expires_in = answer.json()["expires_in"].as_i64().unwrap();
    assert!((118..=120).contains(&expires_in), "{expires_in}");
}

#[tokio::test]
async fn the_platform_publishes_the_keys_that_check_its_tokens_by_their_thumbprints_in_postgres() {
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    let answer = platform.send(Call::new("GET", KEYS, &[])).await;
    assert_eq!(answer.status, 200);
    let keys = answer.json()["keys"].as_array().unwrap().clone();
    assert_eq!(keys.len(), 1);
    let key = &keys[0];
    assert_eq!(
        (&key["kty"], &key["crv"], &key["alg"], &key["use"]),
        (
            &json!("OKP"),
            &json!("Ed25519"),
            &json!("EdDSA"),
            &json!("sig")
        )
    );
    let jwk: Jwk = serde_json::from_value(key.clone()).unwrap();
    let thumbprint = jwk.thumbprint(ThumbprintHash::SHA256).unwrap();
    assert_eq!(key["kid"], json!(thumbprint));
    assert_eq!(part(&token, 0)["kid"], key["kid"]);
    assert!(
        key.get("d").is_none(),
        "the private half is never published"
    );
}

#[tokio::test]
async fn an_exchanged_token_with_a_bad_signature_is_refused_in_postgres() {
    let platform = platformed().await;
    let token = platform.key.sign(&platform.id_claims(END_USER).await);
    let (signed, _) = token.rsplit_once('.').unwrap();
    let forged = format!("{signed}.{}", URL_SAFE_NO_PAD.encode([7_u8; 256]));
    refused_grant(&platform.trade(&forged).await);
    let mut claims = part(&token, 1);
    claims["sub"] = json!("someone-else");
    let parts: Vec<&str> = token.split('.').collect();
    let altered = format!("{}.{}.{}", parts[0], encoded(&claims), parts[2]);
    refused_grant(&platform.trade(&altered).await);
    assert_eq!(platform.person_of(ISSUER, "someone-else").await, None);
}

#[tokio::test]
async fn an_exchanged_token_with_alg_none_or_any_algorithm_but_rs256_is_refused_in_postgres() {
    let platform = platformed().await;
    let claims = platform.id_claims(END_USER).await;
    let kid = platform.key.kid.clone();
    let none = format!(
        "{}.{}.",
        encoded(&json!({"alg": "none", "typ": "JWT", "kid": kid})),
        encoded(&claims)
    );
    refused_grant(&platform.trade(&none).await);
    let provider = ProviderKey::new(&kid);
    platform.egress.0.lock().unwrap().keys = vec![provider.public.clone()];
    assert_eq!(platform.trade(&provider.sign(&claims)).await.status, 200);
    for algorithm in [Algorithm::RS384, Algorithm::RS512, Algorithm::PS256] {
        refused_grant(&platform.trade(&provider.sign_as(algorithm, &claims)).await);
    }
    let modulus = provider.public["n"].as_str().unwrap().to_owned();
    let header = Header {
        kid: Some(kid),
        ..Header::new(Algorithm::HS256)
    };
    let symmetric = EncodingKey::from_secret(modulus.as_bytes()).unwrap();
    let switched = jsonwebtoken::encode(&header, &claims, &symmetric).unwrap();
    refused_grant(&platform.trade(&switched).await);
}

#[tokio::test]
async fn an_exchanged_token_naming_an_unknown_key_id_is_refused_after_asking_once_again_in_postgres()
 {
    let platform = platformed().await;
    let unknown = Key::new("never-published");
    let token = unknown.sign(&platform.id_claims(END_USER).await);
    refused_grant(&platform.trade(&token).await);
    let asked = platform.egress.0.lock().unwrap().asked_kids.clone();
    assert_eq!(asked, [Some("never-published".to_owned())]);
    let without = format!(
        "{}.{}.{}",
        encoded(&json!({"alg": "RS256", "typ": "JWT"})),
        encoded(&platform.id_claims(END_USER).await),
        "c2ln"
    );
    refused_grant(&platform.trade(&without).await);
    assert_eq!(platform.egress.0.lock().unwrap().asked_kids.len(), 1);
}

#[tokio::test]
async fn an_exchanged_token_signed_with_a_rotated_out_key_is_refused_in_postgres() {
    let platform = platformed().await;
    // The provider rotated `old` out: neither its key set nor a second asking lists it.
    let old = Key::new("2025-01-key");
    refused_grant(
        &platform
            .trade(&old.sign(&platform.id_claims(END_USER).await))
            .await,
    );
    let new = Key::new("2027-01-key");
    platform.egress.0.lock().unwrap().rotated = vec![new.public.clone()];
    let rotated_in = new.sign(&platform.id_claims(END_USER).await);
    assert_eq!(platform.trade(&rotated_in).await.status, 200);
}

#[tokio::test]
async fn an_exchanged_token_from_another_issuer_than_its_apps_is_refused_in_postgres() {
    let platform = platformed().await;
    let mut claims = platform.id_claims(END_USER).await;
    claims["iss"] = json!(OTHER_ISSUER);
    refused_grant(&platform.trade(&platform.key.sign(&claims)).await);
    claims["iss"] = json!("https://accounts.untrusted.example");
    refused_grant(&platform.trade(&platform.key.sign(&claims)).await);
    assert_eq!(platform.person_of(OTHER_ISSUER, END_USER).await, None);
}

#[tokio::test]
async fn an_expired_or_premature_exchanged_token_is_refused_by_the_databases_clock_in_postgres() {
    let platform = platformed().await;
    let now = platform.now().await;
    let at = |iat: i64, exp: i64, nbf: Option<i64>| {
        let mut claims =
            json!({"iss": ISSUER, "aud": APP, "sub": END_USER, "iat": iat, "exp": exp});
        if let Some(nbf) = nbf {
            claims["nbf"] = json!(nbf);
        }
        platform.key.sign(&claims)
    };
    // Past its expiry by more than the leeway, issued or valid only from beyond it, or expired
    // within it, which would make a platform token already expired.
    for refused in [
        at(now - 700, now - 61, None),
        at(now + 120, now + 600, None),
        at(now, now + 600, Some(now + 120)),
        at(now - 700, now - 30, None),
    ] {
        refused_grant(&platform.trade(&refused).await);
    }
    let ahead = at(now + 30, now + 600, Some(now + 30));
    assert_eq!(platform.trade(&ahead).await.status, 200);
}

#[tokio::test]
async fn an_exchanged_token_made_for_another_app_or_the_platform_client_is_refused_in_postgres() {
    let platform = platformed().await;
    platform
        .listed_in(&platform.project, (ISSUER, "notes-mobile"))
        .await;
    let base = platform.id_claims(END_USER).await;
    let with = |change: &dyn Fn(&mut Value)| {
        let mut claims = base.clone();
        change(&mut claims);
        platform.key.sign(&claims)
    };
    for refused in [
        with(&|claims| claims["aud"] = json!("notes-mobile")),
        with(&|claims| claims["aud"] = json!(CLIENT)),
        with(&|claims| claims["aud"] = json!([APP, "notes-mobile"])),
        with(&|claims| {
            claims["aud"] = json!([APP, "notes-mobile"]);
            claims["azp"] = json!("notes-mobile");
        }),
        with(&|claims| {
            claims["aud"] = json!(["notes-mobile"]);
            claims["azp"] = json!(APP);
        }),
    ] {
        refused_grant(&platform.trade(&refused).await);
    }
    let named = with(&|claims| {
        claims["aud"] = json!([APP, "notes-mobile"]);
        claims["azp"] = json!(APP);
    });
    assert_eq!(platform.trade(&named).await.status, 200);
}

#[tokio::test]
async fn a_token_made_for_an_app_another_project_lists_trades_for_nothing_here_in_postgres() {
    let platform = platformed().await;
    let (other, _) = super::project(&platform.router, &platform.operator, "other-notes").await;
    let theirs = platform.listed_in(&other, (ISSUER, "other-web")).await;
    let mut claims = platform.id_claims(END_USER).await;
    claims["aud"] = json!("other-web");
    let token = platform.key.sign(&claims);
    refused_grant(&platform.trade(&token).await);
    let here = platform
        .exchange_in(
            &platform.project,
            Some(basic("other-web", &theirs)),
            trading(&token),
        )
        .await;
    refused_as(&here, 401, "invalid_client");
    let there = platform
        .exchange_in(&other, Some(basic("other-web", &theirs)), trading(&token))
        .await;
    assert_eq!(there.status, 200);
    let ours = platform.fresh_token(END_USER).await;
    let ours_there = platform
        .exchange_in(&other, Some(basic("other-web", &theirs)), trading(&ours))
        .await;
    refused_grant(&ours_there);
}

#[tokio::test]
async fn a_platform_token_in_place_of_an_id_token_is_refused_at_the_exchange_in_postgres() {
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    refused_grant(&platform.trade(&token).await);
    let typed = form(&[
        ("grant_type", GRANT),
        ("subject_token", &token),
        ("subject_token_type", ACCESS_TOKEN),
    ]);
    let app = basic(APP, &platform.app_secret().await);
    let answer = platform
        .exchange_in(&platform.project, Some(app), typed)
        .await;
    refused_as(&answer, 400, "invalid_request");
}

#[tokio::test]
async fn an_exchange_without_the_apps_secret_or_with_another_apps_is_invalid_client_in_postgres() {
    let platform = platformed().await;
    let token = platform.key.sign(&platform.id_claims(END_USER).await);
    let secret = platform.app_secret().await;
    let other = platform
        .listed_in(&platform.project, (ISSUER, "notes-mobile"))
        .await;
    for authorization in [
        None,
        Some(basic(APP, "not-the-secret")),
        Some(basic(APP, &other)),
        Some(basic("unlisted-app", &secret)),
        Some(format!("Bearer {secret}")),
        Some(format!("Basic {}", STANDARD.encode(APP))),
    ] {
        let answer = platform
            .exchange_in(&platform.project, authorization, trading(&token))
            .await;
        refused_as(&answer, 401, "invalid_client");
        assert!(
            answer.headers["www-authenticate"]
                .to_str()
                .unwrap()
                .starts_with("Basic ")
        );
    }
    let elsewhere = platform
        .exchange_in("not-a-project", Some(basic(APP, &secret)), trading(&token))
        .await;
    refused_as(&elsewhere, 401, "invalid_client");
    assert_eq!(platform.person_of(ISSUER, END_USER).await, None);
}

#[tokio::test]
async fn an_exchange_takes_rfc_8693s_form_and_nothing_else_in_postgres() {
    let platform = platformed().await;
    let token = platform.key.sign(&platform.id_claims(END_USER).await);
    let secret = platform.app_secret().await;
    let app = || Some(basic(APP, &secret));
    let mut extra = trading(&token);
    extra.push_str("&resource=https%3A%2F%2Fapi.notes.example");
    let send = |body: String| platform.exchange_in(&platform.project, app(), body);
    refused_as(&send(extra).await, 400, "invalid_request");
    let other_grant = form(&[
        ("grant_type", "authorization_code"),
        ("subject_token", &token),
        ("subject_token_type", ID_TOKEN),
    ]);
    refused_as(&send(other_grant).await, 400, "unsupported_grant_type");
    let json_body = Call {
        authorization: app(),
        ..Call::new("POST", TOKEN, &[&platform.project]).json(&json!({
            "grant_type": GRANT, "subject_token": token, "subject_token_type": ID_TOKEN
        }))
    };
    refused_as(&platform.send(json_body).await, 400, "invalid_request");
    let asked = form(&[
        ("grant_type", GRANT),
        ("subject_token", &token),
        ("subject_token_type", ID_TOKEN),
        ("requested_token_type", ACCESS_TOKEN),
    ]);
    assert_eq!(send(asked).await.status, 200);
}

#[tokio::test]
async fn a_google_shaped_providers_token_trades_with_its_key_set_at_another_origin_in_postgres() {
    let platform = platformed().await;
    let google = ProviderKey::new("google-2026-12");
    platform
        .egress
        .0
        .lock()
        .unwrap()
        .others
        .insert(GOOGLE.to_owned(), (vec![google.public.clone()], true));
    let project = platform
        .project_trusting(
            "google-notes",
            (GOOGLE, "xor-console.apps.googleusercontent.com"),
        )
        .await;
    let secret = platform.listed_in(&project, (GOOGLE, GOOGLE_APP)).await;
    let now = platform.now().await;
    let mut claims = json!({
        "iss": GOOGLE, "azp": GOOGLE_APP, "aud": GOOGLE_APP, "sub": "110169484474386276334",
        "email": "ana@notes.example", "email_verified": true, "hd": "notes.example",
        "at_hash": "HK6E_P6Dh8Y93mRNtsDB1Q", "iat": now, "exp": now + 3600
    });
    let app = || Some(basic(GOOGLE_APP, &secret));
    let answer = platform
        .exchange_in(&project, app(), trading(&google.sign(&claims)))
        .await;
    assert_eq!(
        answer.status,
        200,
        "{}",
        String::from_utf8_lossy(&answer.body)
    );
    claims["iss"] = json!(BARE_GOOGLE);
    let bare = platform
        .exchange_in(&project, app(), trading(&google.sign(&claims)))
        .await;
    refused_grant(&bare);
    assert_eq!(
        platform
            .person_of(BARE_GOOGLE, "110169484474386276334")
            .await,
        None
    );
}

#[tokio::test]
async fn an_apple_shaped_providers_token_with_its_claims_as_strings_trades_in_postgres() {
    let platform = platformed().await;
    let apple = ProviderKey::new("apple-2026-12");
    platform
        .egress
        .0
        .lock()
        .unwrap()
        .others
        .insert(APPLE.to_owned(), (vec![apple.public.clone()], false));
    let project = platform
        .project_trusting("apple-notes", (APPLE, "example.notes.console"))
        .await;
    let secret = platform.listed_in(&project, (APPLE, APPLE_APP)).await;
    let now = platform.now().await;
    let claims = json!({
        "iss": APPLE, "aud": APPLE_APP, "sub": "001234.abcdef0123456789.0123",
        "email": "x2y4@privaterelay.appleid.com", "email_verified": "true",
        "is_private_email": "true", "real_user_status": 2, "nonce_supported": true,
        "auth_time": now, "iat": now, "exp": now + 600
    });
    let answer = platform
        .exchange_in(
            &project,
            Some(basic(APPLE_APP, &secret)),
            trading(&apple.sign(&claims)),
        )
        .await;
    assert_eq!(
        answer.status,
        200,
        "{}",
        String::from_utf8_lossy(&answer.body)
    );
}

#[tokio::test]
async fn the_same_subject_from_two_trusted_issuers_is_two_people_at_the_exchange_in_postgres() {
    let platform = platformed().await;
    let other = platform
        .listed_in(&platform.project, (OTHER_ISSUER, APP))
        .await;
    let here = platform.fresh_token(END_USER).await;
    let mut claims = platform.id_claims(END_USER).await;
    claims["iss"] = json!(OTHER_ISSUER);
    let answer = platform
        .exchange_in(
            &platform.project,
            Some(basic(APP, &other)),
            trading(&platform.key.sign(&claims)),
        )
        .await;
    assert_eq!(answer.status, 200);
    let there = answer.json()["access_token"].as_str().unwrap().to_owned();
    assert_ne!(part(&here, 1)["sub"], part(&there, 1)["sub"]);
    assert_eq!(
        part(&there, 1)["sub"],
        json!(platform.person_of(OTHER_ISSUER, END_USER).await.unwrap())
    );
}

#[tokio::test]
async fn an_id_token_issued_before_the_person_signed_out_trades_for_nothing_in_postgres() {
    let platform = platformed().await;
    let before = platform.key.sign(&platform.id_claims(END_USER).await);
    let token = {
        let answer = platform.trade(&before).await;
        answer.json()["access_token"].as_str().unwrap().to_owned()
    };
    let revoked = platform.revoke_token(&token).await;
    assert_eq!((revoked.status, revoked.body.len()), (200, 0));
    assert_eq!(revoked.headers["cache-control"], "no-store");
    refused_grant(&platform.trade(&before).await);
    let mut after = platform.id_claims(END_USER).await;
    after["iat"] = json!(after["iat"].as_i64().unwrap() + 1);
    let answer = platform.trade(&platform.key.sign(&after)).await;
    assert_eq!(answer.status, 200);
    let fresh = answer.json()["access_token"].as_str().unwrap().to_owned();
    let signed_out: i64 = sqlx::query_scalar(
        "SELECT floor(extract(epoch FROM tokens_after))::bigint FROM person
         WHERE issuer = $1 AND subject = $2",
    )
    .bind(ISSUER)
    .bind(END_USER)
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    assert!(part(&fresh, 1)["iat"].as_i64().unwrap() > signed_out);
}

#[tokio::test]
async fn a_revocation_answers_200_whatever_the_token_and_needs_the_apps_secret_in_postgres() {
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    for garbage in [
        "not-a-token",
        "a.b.c",
        &platform.key.sign(&platform.id_claims(END_USER).await),
    ] {
        assert_eq!(platform.revoke_token(garbage).await.status, 200);
    }
    let without = Call::new("POST", REVOKE, &[&platform.project]).form(form(&[("token", &token)]));
    refused_as(&platform.send(without).await, 401, "invalid_client");
    let wrong = Call {
        authorization: Some(basic(APP, "not-the-secret")),
        ..Call::new("POST", REVOKE, &[&platform.project]).form(form(&[("token", &token)]))
    };
    refused_as(&platform.send(wrong).await, 401, "invalid_client");
    let empty = Call {
        authorization: Some(basic(APP, &platform.app_secret().await)),
        ..Call::new("POST", REVOKE, &[&platform.project]).form(String::new())
    };
    refused_as(&platform.send(empty).await, 400, "invalid_request");
    let still: Option<i64> = sqlx::query_scalar(
        "SELECT floor(extract(epoch FROM NULLIF(tokens_after, '-infinity')))::bigint FROM person
         WHERE issuer = $1 AND subject = $2",
    )
    .bind(ISSUER)
    .bind(END_USER)
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(still, None, "no revocation above signed the person out");
}
