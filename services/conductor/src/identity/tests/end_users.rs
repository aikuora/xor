//! Every end user's route takes the person a platform token names: signed by a key the platform
//! keeps, of this platform and this project, of the kind `at+jwt`, and still counting by the
//! database's clock. Each failure answers the same 401, which never says why; `console`'s cookie is
//! no token there, and a token is no session on `console`'s routes. A sign-out is judged wholly
//! before or after each exchange and each call of an end user's route, which checks its token in
//! the work it changes things in.

use std::sync::atomic::{AtomicBool, Ordering};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Value, json};

use crate::database::testing::{until, until_waiting_for_rows};
use crate::database::{StoreError, Work};
use crate::identity::testing::{key_line, keys};
use crate::identity::{PgIdentity, Signing};
use crate::ids::{PersonId, ProjectId};
use crate::platform::Platform;
use crate::platform::testing::ORIGIN;
use crate::platform_api;

use super::super::adapters::jwt::ProviderTokens;
use super::super::application::{TokenPorts, exchange};
use super::super::domain::{AppCredentials, PlatformClaims, TokenLifetime};
use super::super::ports::{EndUserRow, EndUserStore, PersonTokens, Signer, Stamp};
use super::apps::issuing;
use super::exchange::{APP, END_USER, basic, form, part, trading, trading_fields};
use super::governed::{ACTS, ADMIN, governed};
use super::{Answer, Call, ISSUER, PLATFORM, Platformed, encoded, platformed, platformed_with};

const SESSION: &str = "/v1/projects/{project_id}/sessions/{session_id}";
/// A session no one opened: an end user's call for it answers 404 once its token counts.
const NO_SESSION: &str = "6f1d2c3b-4a5e-4f60-8172-93a4b5c6d7e8";
const APPS: &str = "/v1/projects/{project_id}/apps";

impl Platformed {
    /// The answer of an end user's call, reading a session no one opened, with `authorization`
    /// and `cookie` as sent.
    async fn reading(&self, authorization: Option<String>, cookie: Option<String>) -> Answer {
        let call = Call {
            authorization,
            ..Call::new("GET", SESSION, &[&self.project, NO_SESSION]).with_cookie(cookie)
        };
        self.send(call).await
    }

    /// Whether `token` counts on an end user's route: it gets past to the 404 of a session no one
    /// opened, where any other token gets the 401 that never says why.
    pub(super) async fn counts(&self, token: &str) -> bool {
        let answer = self.reading(Some(format!("Bearer {token}")), None).await;
        refused_or_not_found(&answer);
        answer.status == 404
    }

    /// Lists another app at `ISSUER` and trades `subject`'s ID token through it.
    async fn through_other_app(&self, subject: &str) -> (String, String) {
        let secret = self
            .listed_in(&self.project, (ISSUER, "notes-mobile"))
            .await;
        let mut claims = self.id_claims(subject).await;
        claims["aud"] = json!("notes-mobile");
        let answer = self
            .exchange_in(
                &self.project,
                Some(basic("notes-mobile", &secret)),
                trading(&self.key.sign(&claims)),
            )
            .await;
        let token = answer.json()["access_token"].as_str().unwrap().to_owned();
        (token, secret)
    }
}

/// That `answer` is the end user's route's 401, the same for every failure, or a 404 past it.
fn refused_or_not_found(answer: &Answer) {
    if answer.status == 404 {
        return;
    }
    assert_eq!(answer.status, 401);
    assert_eq!(
        answer.headers["www-authenticate"],
        "Bearer error=\"invalid_token\""
    );
    assert_eq!(answer.json(), json!({"error": "invalid_token"}));
}

/// `token` with its part `index` read as JSON and changed by `change`, its signature kept.
pub(super) fn altered(token: &str, index: usize, change: impl FnOnce(&mut Value)) -> String {
    let mut parts: Vec<String> = token.split('.').map(str::to_owned).collect();
    let mut value = part(token, index);
    change(&mut value);
    parts[index] = encoded(&value);
    parts.join(".")
}

/// A platform token of this platform for `project`'s person `person`, traded through `APP`, signed
/// by `signing` and issued at `issued`, lasting until `expires`.
fn signed(
    signing: &impl Signer,
    (project, person): (&str, &str),
    (issued, expires): (i64, i64),
) -> String {
    signing
        .sign(&PlatformClaims {
            issuer: ORIGIN.to_owned(),
            audience: format!("{ORIGIN}/v1/projects/{project}"),
            subject: person.to_owned(),
            client_id: APP.to_owned(),
            id: "c4f1b0de-7a28-4f4e-9a55-1b0c2d3e4f50".to_owned(),
            issued,
            expires,
            auth_time: None,
        })
        .unwrap()
}

/// The keys of `lines`, signing tokens that last the default lifetime.
pub(super) fn signing(lines: &[&str]) -> Signing {
    Signing {
        keys: keys(lines),
        lifetime: TokenLifetime::default(),
    }
}

#[tokio::test]
async fn an_end_users_call_without_a_platform_token_or_with_a_providers_id_token_is_refused_in_postgres()
 {
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    assert!(platform.counts(&token).await);
    let missing = platform.reading(None, None).await;
    assert_eq!(missing.status, 401);
    refused_or_not_found(&missing);
    let id_token = platform.key.sign(&platform.id_claims(END_USER).await);
    assert!(!platform.counts(&id_token).await);
    let basic = platform
        .reading(Some(basic(APP, &platform.app_secret().await)), None)
        .await;
    assert_eq!(basic.status, 401);
    for nothing in ["", "not-a-token", "a.b.c"] {
        assert!(!platform.counts(nothing).await);
    }
}

#[tokio::test]
async fn a_platform_token_altered_in_its_header_claims_or_signature_is_refused_in_postgres() {
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    let other = platform.fresh_token("someone-else").await;
    let header = altered(&token, 0, |header| header["kid"] = json!("another-key"));
    let typ = altered(&token, 0, |header| header["typ"] = json!("JWT"));
    let person = part(&other, 1)["sub"].clone();
    let claims = altered(&token, 1, |claims| claims["sub"] = person);
    let longer = altered(&token, 1, |claims| {
        claims["exp"] = json!(claims["exp"].as_i64().unwrap() + 3600);
    });
    let (signed, _) = token.rsplit_once('.').unwrap();
    let signature = format!("{signed}.{}", URL_SAFE_NO_PAD.encode([7_u8; 64]));
    for refused in [header, typ, claims, longer, signature] {
        assert!(!platform.counts(&refused).await, "{refused}");
    }
    assert!(platform.counts(&token).await);
}

/// `token` forged with its key id kept: with `alg` none and no signature, and signed HS256 with
/// the platform's public key as the secret, as a check that took the header's word would accept.
pub(super) async fn forged(platform: &Platformed, token: &str) -> [String; 2] {
    let header = part(token, 0);
    let none = format!(
        "{}.{}.",
        encoded(&json!({"alg": "none", "typ": "at+jwt", "kid": header["kid"]})),
        token.split('.').nth(1).unwrap()
    );
    let keys = platform.send(Call::new("GET", "/v1/token/keys", &[])).await;
    let public = keys.json()["keys"][0]["x"].as_str().unwrap().to_owned();
    let switched = Header {
        typ: Some("at+jwt".to_owned()),
        kid: header["kid"].as_str().map(str::to_owned),
        ..Header::new(Algorithm::HS256)
    };
    let symmetric = EncodingKey::from_secret(public.as_bytes()).unwrap();
    let hs256 = jsonwebtoken::encode(&switched, &part(token, 1), &symmetric).unwrap();
    [none, hs256]
}

#[tokio::test]
async fn a_platform_token_with_alg_none_or_an_algorithm_switched_to_hs256_is_refused_in_postgres() {
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    for refused in forged(&platform, &token).await {
        assert!(!platform.counts(&refused).await, "{refused}");
    }
}

#[tokio::test]
async fn an_expired_platform_token_is_refused_by_the_databases_clock_in_postgres() {
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    let person = part(&token, 1)["sub"].as_str().unwrap().to_owned();
    let now = platform.now().await;
    let keys = &platform.platform.signing.keys;
    let ids = (platform.project.as_str(), person.as_str());
    assert!(platform.counts(&signed(keys, ids, (now, now + 60))).await);
    assert!(!platform.counts(&signed(keys, ids, (now, now))).await);
}

#[tokio::test]
async fn a_platform_token_lasting_longer_than_the_platform_issues_is_refused_in_postgres() {
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    let person = part(&token, 1)["sub"].as_str().unwrap().to_owned();
    let now = platform.now().await;
    let signing = &platform.platform.signing;
    let lifetime = i64::from(signing.lifetime.seconds());
    let ids = (platform.project.as_str(), person.as_str());
    assert!(
        platform
            .counts(&signed(&signing.keys, ids, (now, now + lifetime)))
            .await
    );
    let longer = signed(&signing.keys, ids, (now, now + lifetime + 1));
    assert!(!platform.counts(&longer).await);
}

#[tokio::test]
async fn a_platform_token_signed_by_a_key_no_longer_kept_is_refused_in_postgres() {
    let (old, new) = (key_line(), key_line());
    let platform = platformed_with(|platform| Platform {
        signing: signing(&[&old]),
        ..platform
    })
    .await;
    let token = platform.fresh_token(END_USER).await;
    let rotating = |lines: &[&str]| {
        platform_api(Platform {
            signing: signing(lines),
            ..platform.platform.clone()
        })
    };
    let reading = |router: axum::Router, token: String| {
        let platform = &platform;
        async move {
            let call =
                Call::new("GET", SESSION, &[&platform.project, NO_SESSION]).with_token(&token);
            platform.send_to(&router, PLATFORM, call).await.status
        }
    };
    assert_eq!(reading(rotating(&[&old, &new]), token.clone()).await, 404);
    let moved = rotating(&[&new, &old]);
    assert_eq!(reading(moved.clone(), token.clone()).await, 404);
    let call = Call::new("GET", "/v1/token/keys", &[]);
    let published = platform.send_to(&moved, PLATFORM, call).await.json();
    assert_eq!(published["keys"].as_array().unwrap().len(), 2);
    assert_eq!(reading(rotating(&[&new]), token.clone()).await, 401);
    let stranger = keys(&[&key_line()]);
    let person = part(&token, 1)["sub"].as_str().unwrap().to_owned();
    let now = platform.now().await;
    let forged = signed(&stranger, (&platform.project, &person), (now, now + 60));
    assert!(!platform.counts(&forged).await);
}

#[tokio::test]
async fn a_platform_token_traded_for_another_project_is_refused_in_postgres() {
    let platform = platformed().await;
    let (other, _) = super::project(&platform.router, &platform.operator, "other-notes").await;
    let theirs = platform.end_user_in(&other, ("other-web", END_USER)).await;
    assert!(!platform.counts(&theirs).await);
    let ours = platform.fresh_token(END_USER).await;
    let elsewhere = Call::new("GET", SESSION, &[&other, NO_SESSION]).with_token(&ours);
    assert_eq!(platform.send(elsewhere).await.status, 401);
    let audience = format!("{ORIGIN}/v1/projects/{other}");
    let moved = altered(&ours, 1, |claims| claims["aud"] = json!(audience));
    let call = Call::new("GET", SESSION, &[&other, NO_SESSION]).with_token(&moved);
    assert_eq!(platform.send(call).await.status, 401);
}

#[tokio::test]
async fn a_platform_token_issued_before_its_person_signed_out_is_refused_in_every_app_in_postgres()
{
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    let (elsewhere, _) = platform.through_other_app(END_USER).await;
    let someone = platform.fresh_token("someone-else").await;
    assert!(platform.counts(&elsewhere).await);
    let revoked = platform.revoke_token(&token).await;
    assert_eq!(revoked.status, 200);
    assert!(!platform.counts(&token).await);
    assert!(!platform.counts(&elsewhere).await);
    assert!(
        platform.counts(&someone).await,
        "another person stays signed in"
    );
    let mut claims = platform.id_claims(END_USER).await;
    claims["iat"] = json!(claims["iat"].as_i64().unwrap() + 1);
    let traded = platform.trade(&platform.key.sign(&claims)).await;
    assert_eq!(traded.status, 200);
    let fresh = traded.json()["access_token"].as_str().unwrap().to_owned();
    assert!(platform.counts(&fresh).await);
}

#[tokio::test]
async fn a_revocation_through_another_app_or_of_an_altered_token_signs_no_one_out_in_postgres() {
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    let (_, secret) = platform.through_other_app("someone-else").await;
    let call = Call {
        authorization: Some(basic("notes-mobile", &secret)),
        ..Call::new("POST", super::exchange::REVOKE, &[&platform.project])
            .form(form(&[("token", &token)]))
    };
    assert_eq!(platform.send(call).await.status, 200);
    assert!(platform.counts(&token).await);
    let other = altered(&token, 1, |claims| claims["sub"] = json!(NO_SESSION));
    assert_eq!(platform.revoke_token(&other).await.status, 200);
    assert!(platform.counts(&token).await);
}

#[tokio::test]
async fn consoles_session_cookie_on_an_end_users_route_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    let cookie = platform.reading(None, Some(session.clone())).await;
    assert_eq!(cookie.status, 401);
    refused_or_not_found(&cookie);
    let token = platform.fresh_token(END_USER).await;
    let both = platform
        .reading(Some(format!("Bearer {token}")), Some(session))
        .await;
    assert_eq!(both.status, 401);
    refused_or_not_found(&both);
}

#[tokio::test]
async fn a_platform_token_on_a_console_route_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    let token = platform.fresh_token(END_USER).await;
    let listed = platform.read(&session, APPS, &[&platform.project]).await;
    assert_eq!(listed.status, 200);
    for cookie in [None, Some(session.clone())] {
        let read = Call::new("GET", APPS, &[&platform.project])
            .with_cookie(cookie.clone())
            .with_token(&token);
        assert_eq!(platform.send(read).await.status, 401);
        let body = json!({"kind": "enter_credential", "connector": "notes"});
        let asked = Call::new("POST", ACTS, &[&platform.project])
            .console_json(&body)
            .with_cookie(cookie)
            .with_token(&token);
        assert_eq!(platform.send(asked).await.status, 401);
    }
}

/// `PgIdentity`'s people, pausing once an exchange's work holds the person it read until the test
/// lets it go on.
struct Paused<'a> {
    people: &'a PgIdentity,
    held: &'a AtomicBool,
    released: &'a AtomicBool,
}

impl EndUserStore for Paused<'_> {
    async fn begin(&self, project: &ProjectId) -> Result<Work, StoreError> {
        EndUserStore::begin(self.people, project).await
    }

    async fn now(&self, work: &mut Work) -> Result<i64, StoreError> {
        self.people.now(work).await
    }

    async fn end_user(
        &self,
        work: &mut Work,
        project: &ProjectId,
        person: (&str, &str),
    ) -> Result<EndUserRow, StoreError> {
        let row = self.people.end_user(work, project, person).await?;
        self.held.store(true, Ordering::SeqCst);
        until(|| self.released.load(Ordering::SeqCst)).await;
        Ok(row)
    }

    async fn stamp(&self, work: &mut Work, first: i64) -> Result<Stamp, StoreError> {
        self.people.stamp(work, first).await
    }

    async fn tokens_of(
        &self,
        work: &mut Work,
        person: &PersonId,
    ) -> Result<Option<PersonTokens>, StoreError> {
        self.people.tokens_of(work, person).await
    }

    async fn sign_out(
        &self,
        work: &mut Work,
        person: (&PersonId, &str),
    ) -> Result<bool, StoreError> {
        self.people.sign_out(work, person).await
    }
}

#[tokio::test]
async fn a_sign_out_while_an_exchange_holds_its_person_waits_for_it_then_stops_its_token_in_postgres()
 {
    let platform = platformed().await;
    let token = platform.fresh_token(END_USER).await;
    let (held, released) = (AtomicBool::new(false), AtomicBool::new(false));
    let paused = Paused {
        people: &platform.platform.identity,
        held: &held,
        released: &released,
    };
    let ports = TokenPorts {
        store: &paused,
        providers: &platform.platform.egress,
        id_tokens: &ProviderTokens,
        signer: &platform.platform.signing.keys,
        apps: &platform.platform.tenancy,
    };
    let project = ProjectId::parse(&platform.project).unwrap();
    let fields = trading_fields(&platform.key.sign(&platform.id_claims(END_USER).await));
    let app = AppCredentials::from_basic(&basic(APP, &platform.app_secret().await));
    let exchanging = exchange(&ports, issuing(), &project, (app, &fields));
    let signed_out = AtomicBool::new(false);
    let signing_out = async {
        until(|| held.load(Ordering::SeqCst)).await;
        let answer = platform.revoke_token(&token).await;
        signed_out.store(true, Ordering::SeqCst);
        answer.status
    };
    let releasing = async {
        until(|| held.load(Ordering::SeqCst)).await;
        until_waiting_for_rows(&platform.database, 1, || signed_out.load(Ordering::SeqCst)).await;
        let waited = !signed_out.load(Ordering::SeqCst);
        released.store(true, Ordering::SeqCst);
        waited
    };
    let (exchanged, status, waited) = tokio::join!(exchanging, signing_out, releasing);
    assert!(
        waited,
        "the sign-out did not wait for the exchange under way"
    );
    assert_eq!(status, 200);
    let issued = exchanged.unwrap();
    assert!(
        !platform.counts(&issued.token).await,
        "a token issued as its person signed out counts"
    );
}

#[tokio::test]
async fn a_tool_call_asked_while_its_person_signs_out_is_judged_wholly_after_the_sign_out_in_postgres()
 {
    let (platform, _) = governed().await;
    let token = platform.end_user(END_USER).await;
    let project = ProjectId::parse(&platform.project).unwrap();
    let person = PersonId::parse(&platform.person_id(END_USER).await).unwrap();
    let mut work = Work::begin(&platform.database.app, &project).await.unwrap();
    let people = &platform.platform.identity;
    assert!(people.sign_out(&mut work, (&person, ISSUER)).await.unwrap());
    let called = AtomicBool::new(false);
    let calling = async {
        let answer = platform.tool_call_as(&token, "add_note").await;
        called.store(true, Ordering::SeqCst);
        answer
    };
    let committing = async {
        until_waiting_for_rows(&platform.database, 1, || called.load(Ordering::SeqCst)).await;
        let waited = !called.load(Ordering::SeqCst);
        work.commit().await.unwrap();
        waited
    };
    let (answer, waited) = tokio::join!(calling, committing);
    assert!(
        waited,
        "the tool call did not wait for the sign-out under way"
    );
    refused_or_not_found(&answer);
    assert_eq!(answer.status, 401);
    assert_eq!(platform.rows("run").await, 0);
}

#[tokio::test]
async fn an_approval_answer_under_way_when_its_person_signs_out_is_judged_wholly_before_the_sign_out_in_postgres()
 {
    let (platform, _) = governed().await;
    let (run, approval) = platform.waiting_run().await;
    let token = platform.end_user(END_USER).await;
    // The run is held, so the answer waits as it holds it, past its token's check.
    let mut held = platform.database.admin.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM run WHERE id = $1::uuid FOR UPDATE")
        .bind(&run)
        .execute(&mut *held)
        .await
        .unwrap();
    let (answered, signed_out) = (AtomicBool::new(false), AtomicBool::new(false));
    let answering = async {
        let answer = platform.approve_run_as(&token, &approval).await;
        answered.store(true, Ordering::SeqCst);
        answer
    };
    let signing_out = async {
        until_waiting_for_rows(&platform.database, 1, || answered.load(Ordering::SeqCst)).await;
        let answer = platform.revoke_token(&token).await;
        signed_out.store(true, Ordering::SeqCst);
        answer.status
    };
    let releasing = async {
        until_waiting_for_rows(&platform.database, 1, || answered.load(Ordering::SeqCst)).await;
        until_waiting_for_rows(&platform.database, 2, || signed_out.load(Ordering::SeqCst)).await;
        let waited = !signed_out.load(Ordering::SeqCst);
        held.rollback().await.unwrap();
        waited
    };
    let (answer, status, waited) = tokio::join!(answering, signing_out, releasing);
    assert!(waited, "the sign-out did not wait for the answer under way");
    assert_eq!(answer.status, 200, "{:?}", answer.json());
    assert_eq!(answer.json()["state"], "approved");
    assert_eq!(status, 200);
    assert!(!platform.counts(&token).await);
}
