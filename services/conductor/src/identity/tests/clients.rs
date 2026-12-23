//! Governance clients: a client the installer registered sends a project admin to `authorize`,
//! gets a one-time code back at its own redirect address with its `state`, and trades it once,
//! within 60 seconds and with its PKCE verifier, for a governance token of 15 minutes. Every
//! governance route takes that token, checked again on each request against its row by the
//! database's clock, and no cookie beside it; no other kind of token passes for one, and a
//! governance token passes for no other.

use serde_json::{Value, json};

use crate::identity::testing::{key_line, keys};
use crate::identity::{Governing, Signing, TokenLifetime, read_clients};
use crate::platform::Platform;
use crate::platform::testing::ORIGIN;
use crate::platform_api;

use super::end_users::{altered, forged};
use super::exchange::{form, part};
use super::governed::{ACTS, ADMIN, CHANGES};
use super::{
    Answer, Call, GOVERNANCE, ISSUER, Platformed, Started, platformed, query_value, started,
};

pub const AUTHORIZE: &str = "/v1/projects/{project_id}/authorize";
pub const TOKEN: &str = "/v1/projects/{project_id}/governance/token";
pub const GOVERNOR: &str = "/v1/projects/{project_id}/governance";
pub const SIGN_OUT: &str = "/v1/projects/{project_id}/governance/sign-out";
const APPS: &str = "/v1/projects/{project_id}/apps";
const OPERATION: &str = "external/operation.openapi.json";
const DEPLOY: &str = "external/deploy.openapi.json";
/// RFC 7636's own verifier, and its S256 challenge (appendix B).
pub const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
const CHALLENGE: &str = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM";
/// The state every client's sign-in sends.
pub const STATE: &str = "af0ifjsldkj";
/// Someone a trusted provider vouches for who is no project admin.
const STRANGER: &str = "end-user-77";

/// A governance client the tests register, and the redirect address it signs in at.
#[derive(Debug, Clone, Copy)]
pub struct Client {
    pub id: &'static str,
    pub redirect: &'static str,
}

/// A native client, listening on the loopback at a port of its own.
pub const CLI: Client = Client {
    id: "xor-cli",
    redirect: "http://127.0.0.1:53114/callback",
};
/// A browser's client, at its own origin.
pub const WEB: Client = Client {
    id: "admin-web",
    redirect: "https://admin.acme.example/signed-in",
};

/// The query of `client`'s authorization request, with `extra` pairs after its own.
pub fn asking(client: Client, extra: &[(&str, &str)]) -> String {
    let mut pairs = vec![
        ("client_id", client.id),
        ("redirect_uri", client.redirect),
        ("state", STATE),
        ("code_challenge", CHALLENGE),
        ("code_challenge_method", "S256"),
    ];
    pairs.extend_from_slice(extra);
    form(&pairs)
}

impl Platformed {
    /// The answer of `authorize` for the query `query`.
    pub async fn authorize(&self, query: &str) -> Answer {
        self.authorize_at(&self.project, query).await
    }

    /// The answer of `project`'s `authorize` for the query `query`.
    pub async fn authorize_at(&self, project: &str, query: &str) -> Answer {
        let query = format!("?{query}");
        let call = Call {
            query: &query,
            ..Call::new("GET", AUTHORIZE, &[project])
        };
        self.send(call).await
    }

    /// `client`'s sign-in started, as the browser goes on to the provider.
    pub async fn client_start(&self, client: Client, extra: &[(&str, &str)]) -> Started {
        let answer = self.authorize(&asking(client, extra)).await;
        assert_eq!(
            answer.status,
            303,
            "{}",
            String::from_utf8_lossy(&answer.body)
        );
        started(&answer)
    }

    /// The callback's answer once `subject` signed in at `ISSUER` for `started`, the ID token's
    /// claims changed by `change`.
    pub async fn returned(
        &self,
        started: Started,
        subject: &str,
        change: impl FnOnce(&mut Value),
    ) -> Answer {
        let mut claims = self.claims(ISSUER, subject, &started.nonce).await;
        change(&mut claims);
        self.hands_out(self.key.sign(&claims));
        self.callback(Some(started.cookie), &started.state).await
    }

    /// The one-time code `client`'s sign-in of `subject` at `ISSUER` came back with, with its
    /// state.
    pub async fn code(&self, client: Client, subject: &str) -> String {
        let started = self.client_start(client, &[("issuer", ISSUER)]).await;
        let back = self.returned(started, subject, |_| {}).await;
        let location = back.location();
        assert!(location.starts_with(client.redirect), "{location}");
        assert_eq!(query_value(location, "state").as_deref(), Some(STATE));
        query_value(location, "code").unwrap()
    }

    /// The trade's answer for `code`, sent by `client` with `verifier`.
    pub async fn trade_code(&self, client: Client, code: &str, verifier: &str) -> Answer {
        let fields = [
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", client.redirect),
            ("client_id", client.id),
            ("code_verifier", verifier),
        ];
        let call = Call::new("POST", TOKEN, &[&self.project]).form(form(&fields));
        self.send(call).await
    }

    /// A governance token issued to `client` for `subject`, already a project admin.
    pub async fn governance_token(&self, client: Client, subject: &str) -> String {
        let code = self.code(client, subject).await;
        let answer = self.trade_code(client, &code, VERIFIER).await;
        assert_eq!(
            answer.status,
            200,
            "{}",
            String::from_utf8_lossy(&answer.body)
        );
        answer.json()["access_token"].as_str().unwrap().to_owned()
    }

    /// The status of reading the token's person with `token`, on `router`.
    pub async fn governs_on(&self, router: &axum::Router, token: &str) -> u16 {
        let call = Call::new("GET", GOVERNOR, &[&self.project]).with_token(token);
        self.send_to(router, GOVERNANCE, call).await.status
    }

    /// The status of reading the token's person with `token`.
    pub async fn governs(&self, token: &str) -> u16 {
        self.governs_on(&self.router, token).await
    }

    /// The status of a governance sign-out with `token` and `body`.
    pub async fn sign_out_governance(&self, token: &str, body: &Value) -> u16 {
        let call = Call::new("POST", SIGN_OUT, &[&self.project])
            .json(body)
            .with_token(token);
        self.send(call).await.status
    }

    /// The status of a governance route that reads, and of one that changes something, with
    /// `credential` as a bearer and `cookie`.
    async fn governing_with(&self, credential: &str, cookie: Option<String>) -> (u16, u16) {
        let read = Call::new("GET", APPS, &[&self.project])
            .with_token(credential)
            .with_cookie(cookie.clone());
        let body = json!({"kind": "enter_credential", "connector": "notes"});
        let asked = Call::new("POST", ACTS, &[&self.project])
            .json(&body)
            .with_token(credential)
            .with_cookie(cookie);
        (self.send(read).await.status, self.send(asked).await.status)
    }
}

/// What a refused sign-in sent the browser back to `client` with: its `error`, `reason` and
/// `state`, and whether it carried a code.
fn denial(client: Client, answer: &Answer) -> (String, String, String, bool) {
    let location = answer.location();
    assert!(location.starts_with(client.redirect), "{location}");
    let value = |name| query_value(location, name).unwrap_or_default();
    let coded = query_value(location, "code").is_some();
    (value("error"), value("reason"), value("state"), coded)
}

#[tokio::test]
async fn a_registered_clients_code_trades_once_for_a_governance_token_of_its_person_in_postgres() {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    let code = platform.code(CLI, ADMIN).await;
    let traded = platform.trade_code(CLI, &code, VERIFIER).await;
    assert_eq!(traded.status, 200);
    assert_eq!(traded.headers["cache-control"], "no-store");
    let issued = traded.json();
    assert_eq!(
        (&issued["token_type"], &issued["expires_in"]),
        (&json!("Bearer"), &json!(900))
    );
    let token = issued["access_token"].as_str().unwrap();
    let (header, claims) = (part(token, 0), part(token, 1));
    assert_eq!(
        (&header["typ"], &header["alg"]),
        (&json!("at+jwt"), &json!("EdDSA"))
    );
    let audience = format!("{ORIGIN}/v1/projects/{}/governance", platform.project);
    assert_eq!(
        (&claims["iss"], &claims["aud"]),
        (&json!(ORIGIN), &json!(audience))
    );
    assert_eq!(claims["client_id"], CLI.id);
    assert!(claims["auth_time"].is_i64());
    let read = Call::new("GET", GOVERNOR, &[&platform.project]).with_token(token);
    let governor = platform.send(read).await.json();
    assert_eq!(governor["person_id"], claims["sub"]);
    assert_eq!(
        (&governor["issuer"], &governor["subject"]),
        (&json!(ISSUER), &json!(ADMIN))
    );
    assert_eq!(
        (&governor["client_id"], &governor["project_name"]),
        (&json!(CLI.id), &json!("acme-notes"))
    );
    let again = platform.trade_code(CLI, &code, VERIFIER).await;
    assert_eq!(
        (again.status, again.json()),
        (400, json!({"error": "invalid_grant"}))
    );
    let (listed, _) = platform.governing_with(token, None).await;
    assert_eq!(listed, 200);
}

#[tokio::test]
async fn a_governance_sign_in_ends_only_at_a_registered_client_and_its_own_redirect_address_in_postgres()
 {
    let platform = platformed().await;
    let unregistered = [
        ("evil-cli", CLI.redirect),
        (CLI.id, "https://evil.example/callback"),
        (CLI.id, "http://127.0.0.1:53114/elsewhere"),
        (CLI.id, "http://localhost:53114/callback"),
        (CLI.id, "http://127.0.0.1:53114/callback#part"),
        (WEB.id, "https://admin.acme.example.evil.example/signed-in"),
        (WEB.id, "https://admin.acme.example/signed-in/../other"),
        (WEB.id, CLI.redirect),
    ];
    for (id, redirect) in unregistered {
        let client = Client { id, redirect };
        let answer = platform
            .authorize(&asking(client, &[("issuer", ISSUER)]))
            .await;
        assert_eq!(answer.status, 400, "{client:?}");
        assert!(!answer.headers.contains_key("location"));
        assert_eq!(answer.cookie("__Host-xor_sign_in"), None);
    }
    let long = "s".repeat(257);
    for wrong in [
        form(&[("client_id", CLI.id), ("redirect_uri", CLI.redirect)]),
        asking(CLI, &[]).replace(STATE, &long),
        asking(CLI, &[]).replace(CHALLENGE, "too-short"),
        asking(CLI, &[]).replace("S256", "plain"),
        asking(CLI, &[("act", "not-an-act")]),
    ] {
        assert_eq!(platform.authorize(&wrong).await.status, 400, "{wrong}");
    }
    // A native client's loopback address matches on whatever port it listens on.
    let elsewhere = Client {
        id: CLI.id,
        redirect: "http://127.0.0.1:61000/callback",
    };
    let started = platform
        .client_start(elsewhere, &[("issuer", ISSUER)])
        .await;
    assert!(started.url.starts_with(&format!("{ISSUER}/authorize")));
}

#[tokio::test]
async fn a_code_trades_for_nothing_without_its_verifier_from_another_client_or_address_or_once_expired_in_postgres()
 {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    let code = platform.code(CLI, ADMIN).await;
    let other_port = Client {
        id: CLI.id,
        redirect: "http://127.0.0.1:1/callback",
    };
    let wrong = "a".repeat(43);
    for (client, verifier) in [
        (CLI, wrong.as_str()),
        (WEB, VERIFIER),
        (other_port, VERIFIER),
    ] {
        let answer = platform.trade_code(client, &code, verifier).await;
        assert_eq!(
            (answer.status, answer.json()),
            (400, json!({"error": "invalid_grant"}))
        );
    }
    let base = [
        ("grant_type", "authorization_code"),
        ("code", code.as_str()),
        ("redirect_uri", CLI.redirect),
        ("client_id", CLI.id),
    ];
    let mut extra = base.to_vec();
    extra.extend([("code_verifier", VERIFIER), ("client_secret", "x")]);
    let mut implicit = base.to_vec();
    implicit[0] = ("grant_type", "implicit");
    implicit.push(("code_verifier", VERIFIER));
    for body in [form(&base), form(&extra), form(&implicit)] {
        let call = Call::new("POST", TOKEN, &[&platform.project]).form(body);
        assert_eq!(platform.send(call).await.status, 400);
    }
    let json = Call::new("POST", TOKEN, &[&platform.project]).json(&json!({"code": code}));
    assert_eq!(platform.send(json).await.status, 400);
    // Nothing refused spent it: its own client, address and verifier trade it.
    assert_eq!(platform.trade_code(CLI, &code, VERIFIER).await.status, 200);
    let late = platform.code(CLI, ADMIN).await;
    sqlx::query("UPDATE sign_in SET code_expires_at = now() WHERE code_used_at IS NULL")
        .execute(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(platform.trade_code(CLI, &late, VERIFIER).await.status, 400);
}

#[tokio::test]
async fn a_governance_token_altered_or_with_alg_none_or_hs256_is_refused_in_postgres() {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    let token = platform.governance_token(CLI, ADMIN).await;
    let platform_audience = format!("{ORIGIN}/v1/projects/{}", platform.project);
    let mut refused = vec![
        altered(&token, 0, |header| header["kid"] = json!("another-key")),
        altered(&token, 0, |header| header["typ"] = json!("JWT")),
        altered(&token, 1, |claims| claims["aud"] = json!(platform_audience)),
        altered(&token, 1, |claims| claims["client_id"] = json!(WEB.id)),
        altered(&token, 1, |claims| {
            claims["jti"] = json!("7a1c3e5f-0000-4000-8000-0000000000ff");
        }),
    ];
    let (signed, _) = token.rsplit_once('.').unwrap();
    refused.push(format!("{signed}.{}", "A".repeat(86)));
    refused.extend(forged(&platform, &token).await);
    for forgery in refused {
        assert_eq!(platform.governs(&forgery).await, 401, "{forgery}");
        assert_eq!(platform.governing_with(&forgery, None).await, (401, 401));
    }
    assert_eq!(platform.governs(&token).await, 200);
}

#[tokio::test]
async fn a_governance_token_of_another_project_expired_or_whose_key_or_client_is_gone_is_refused_in_postgres()
 {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    let token = platform.governance_token(CLI, ADMIN).await;
    let (other, _) = super::project(&platform.router, &platform.operator, "other-notes").await;
    let elsewhere = Call::new("GET", GOVERNOR, &[&other]).with_token(&token);
    assert_eq!(platform.send(elsewhere).await.status, 401);
    let rotated = platform_api(Platform {
        signing: Signing {
            keys: keys(&[&key_line()]),
            lifetime: TokenLifetime::default(),
        },
        ..platform.platform.clone()
    });
    assert_eq!(platform.governs_on(&rotated, &token).await, 401);
    let unregistered = platform_api(Platform {
        governing: Governing {
            clients: read_clients(
                r#"[{"id": "admin-web", "redirect_uris": ["https://a.example/b"]}]"#,
            )
            .unwrap(),
            lifetime: TokenLifetime::default(),
        },
        ..platform.platform.clone()
    });
    assert_eq!(platform.governs_on(&unregistered, &token).await, 401);
    assert_eq!(platform.governs(&token).await, 200);
    // Its expiry is the database's clock's: no wait, the row says it is over.
    sqlx::query(
        "UPDATE governance_token SET issued_at = issued_at - interval '1 hour', expires_at = now()",
    )
    .execute(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(platform.governs(&token).await, 401);
}

#[tokio::test]
async fn a_clients_sign_in_returns_its_state_once_and_no_other_site_gets_its_code_in_postgres() {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    let started = platform.client_start(CLI, &[("issuer", ISSUER)]).await;
    let (cookie, state) = (started.cookie.clone(), started.state.clone());
    let back = platform.returned(started, ADMIN, |_| {}).await;
    assert_eq!(
        query_value(back.location(), "state").as_deref(),
        Some(STATE)
    );
    // The only cookie it sets is the removal of its own sign-in's: it opens no session.
    let set = back.cookies();
    assert_eq!(set.len(), 1, "{set:?}");
    assert!(set[0].starts_with("__Host-xor_sign_in=;"), "{set:?}");
    // A state used or not its own sends the browser nowhere, since no client is known to send it to.
    let replayed = platform.callback(Some(cookie), &state).await;
    assert_eq!(replayed.status, 400);
    assert!(!replayed.headers.contains_key("location"));
    let fresh = platform.client_start(CLI, &[("issuer", ISSUER)]).await;
    let mismatched = platform
        .callback(Some(fresh.cookie.clone()), "another-state")
        .await;
    assert_eq!(mismatched.status, 400);
    assert_eq!(platform.callback(None, &fresh.state).await.status, 400);
    // A site that sends the browser to sign in for itself names an address no client registered.
    let theirs = Client {
        id: CLI.id,
        redirect: "https://evil.example/callback",
    };
    assert_eq!(
        platform
            .authorize(&asking(theirs, &[("issuer", ISSUER)]))
            .await
            .status,
        400
    );
    // A sign-in it forces for a registered client ends at that client, and its code trades for
    // nothing without the verifier only that client holds.
    let forced = platform.code(CLI, ADMIN).await;
    let guessed = "b".repeat(43);
    assert_eq!(
        platform.trade_code(CLI, &forced, &guessed).await.status,
        400
    );
}

#[tokio::test]
async fn a_governance_token_stops_at_its_sign_out_and_every_one_at_signing_out_all_in_postgres() {
    let platform = platformed().await;
    let admitted = platform.admin(ADMIN).await;
    let first = platform.governance_token(CLI, ADMIN).await;
    let second = platform.governance_token(CLI, ADMIN).await;
    let browser = platform.governance_token(WEB, ADMIN).await;
    let platform_token = platform.fresh_token(ADMIN).await;
    assert_eq!(platform.sign_out_governance(&first, &json!({})).await, 204);
    assert_eq!(platform.governs(&first).await, 401);
    assert_eq!(platform.sign_out_governance(&first, &json!({})).await, 401);
    assert_eq!(platform.governs(&second).await, 200);
    assert_eq!(
        platform
            .sign_out_governance(&browser, &json!({"all": true}))
            .await,
        204
    );
    for token in [&second, &browser, &admitted] {
        assert_eq!(platform.governs(token).await, 401);
    }
    // The person's platform tokens are not governance tokens.
    assert!(platform.counts(&platform_token).await);
    let unknown = Call::new("POST", SIGN_OUT, &[&platform.project]).json(&json!({"every": true}));
    assert_eq!(
        platform
            .send(unknown.with_token(&platform.governance_token(CLI, ADMIN).await))
            .await
            .status,
        400
    );
}

#[tokio::test]
async fn a_governance_token_on_the_platform_operation_or_deploy_api_is_refused_in_postgres() {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    let token = platform.governance_token(CLI, ADMIN).await;
    assert!(!platform.counts(&token).await);
    let usage = Call::new(
        "GET",
        "/v1/projects/{project_id}/usage",
        &[&platform.project],
    );
    let usage = platform
        .send_to(&platform.router, OPERATION, usage.with_token(&token))
        .await;
    assert_eq!(usage.status, 401);
    let path = "/v1/projects/{project}/versions/{version}";
    let version = Call::new("GET", path, &[&platform.project, "1"]).with_token(&token);
    assert_eq!(
        platform
            .send_to(&platform.router, DEPLOY, version)
            .await
            .status,
        401
    );
}

#[tokio::test]
async fn a_platform_token_deploy_or_operator_credential_or_id_token_on_the_governance_api_is_refused_in_postgres()
 {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    let platform_token = platform.fresh_token(ADMIN).await;
    let id_token = platform
        .key
        .sign(&platform.claims(ISSUER, ADMIN, "a-nonce").await);
    let made = Call {
        bearer: Some(platform.operator.clone()),
        ..Call::new(
            "POST",
            "/v1/projects/{project}/deploy-credentials",
            &[&platform.project],
        )
    };
    let deploy = platform
        .send_to(&platform.router, OPERATION, made)
        .await
        .json()["credential"]
        .as_str()
        .unwrap()
        .to_owned();
    for credential in [platform_token, id_token, deploy, platform.operator.clone()] {
        assert_eq!(platform.governs(&credential).await, 401);
        assert_eq!(platform.governing_with(&credential, None).await, (401, 401));
        let waiting = Call::new("GET", CHANGES, &[&platform.project]).with_token(&credential);
        assert_eq!(platform.send(waiting).await.status, 401);
    }
}

#[tokio::test]
async fn someone_who_is_not_a_project_admin_gets_no_governance_token_and_is_recorded_and_limited_in_postgres()
 {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    for _ in 0..5 {
        let started = platform.client_start(CLI, &[("issuer", ISSUER)]).await;
        let back = platform.returned(started, STRANGER, |_| {}).await;
        let denied = (
            "access_denied".to_owned(),
            "not-admin".to_owned(),
            STATE.to_owned(),
            false,
        );
        assert_eq!(denial(CLI, &back), denied);
    }
    let started = platform.client_start(CLI, &[("issuer", ISSUER)]).await;
    let limited = platform.returned(started, STRANGER, |_| {}).await;
    assert_eq!(denial(CLI, &limited).1, "limited");
    assert_eq!(platform.count("refusals").await, 5);
    // Someone no longer a project admin governs nothing, and their code trades for nothing.
    let token = platform.governance_token(CLI, ADMIN).await;
    let code = platform.code(CLI, ADMIN).await;
    sqlx::query("DELETE FROM project_admin")
        .execute(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(platform.governs(&token).await, 403);
    assert_eq!(platform.governing_with(&token, None).await, (403, 403));
    assert_eq!(platform.trade_code(CLI, &code, VERIFIER).await.status, 400);
}

#[tokio::test]
async fn every_governance_route_takes_a_governance_token_and_no_cookie_beside_it_in_postgres() {
    let platform = platformed().await;
    let token = platform.admin(ADMIN).await;
    assert_eq!(platform.governing_with(&token, None).await, (200, 201));
    // Whatever cookie a browser sends beside it, the request is refused as one without a token:
    // the session cookie no route sets any more, a sign-in's own, or any other.
    let started = platform.client_start(CLI, &[("issuer", ISSUER)]).await;
    let session = format!(
        "__Host-xor_session={}.{}",
        platform.project, platform.invitation
    );
    for cookie in [session.as_str(), &started.cookie, "theme=dark"] {
        let sent = Some(cookie.to_owned());
        assert_eq!(
            platform.governing_with(&token, sent.clone()).await,
            (401, 401),
            "{cookie}"
        );
        let read = Call::new("GET", GOVERNOR, &[&platform.project]).with_cookie(sent.clone());
        assert_eq!(platform.send(read).await.status, 401, "{cookie}");
        let read = Call::new("GET", APPS, &[&platform.project]).with_cookie(sent.clone());
        assert_eq!(platform.send(read).await.status, 401, "{cookie}");
        let out = Call::new("POST", SIGN_OUT, &[&platform.project])
            .json(&json!({}))
            .with_token(&token)
            .with_cookie(sent);
        assert_eq!(platform.send(out).await.status, 401, "{cookie}");
    }
    // With a token, a body must still be JSON.
    let body = json!({"kind": "enter_credential", "connector": "notes"}).to_string();
    let plain = Call {
        content_type: Some("text/plain"),
        body: Some(body),
        ..Call::new("POST", ACTS, &[&platform.project]).with_token(&token)
    };
    assert_eq!(platform.send(plain).await.status, 415);
    assert_eq!(platform.governs(&token).await, 200);
}

#[tokio::test]
async fn an_invitation_is_redeemed_through_a_clients_sign_in_at_the_projects_issuer_in_postgres() {
    let platform = platformed().await;
    // The project trusts two issuers, so a sign-in that names none goes back refused.
    let unnamed = platform.authorize(&asking(CLI, &[])).await;
    assert_eq!(denial(CLI, &unnamed).1, "provider");
    let none = asking(
        CLI,
        &[
            ("issuer", ISSUER),
            ("invitation", "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94"),
        ],
    );
    assert_eq!(denial(CLI, &platform.authorize(&none).await).1, "sign-in");
    let invitation = platform.invitation.clone();
    let extra = [
        ("issuer", ISSUER),
        ("invitation", invitation.as_str()),
        ("login_hint", "ada@acme.example"),
    ];
    let started = platform.client_start(CLI, &extra).await;
    assert_eq!(
        query_value(&started.url, "login_hint").as_deref(),
        Some("ada@acme.example")
    );
    assert_eq!(query_value(&started.url, "prompt"), None);
    let back = platform.returned(started, ADMIN, |_| {}).await;
    let code = query_value(back.location(), "code").unwrap();
    assert_eq!(platform.trade_code(CLI, &code, VERIFIER).await.status, 200);
    assert_eq!(platform.count("project_admin").await, 1);
}
