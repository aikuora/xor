//! The team issuer's ID tokens get every check another provider's do before their role claim is
//! read: signature, algorithm, issuer, audience, expiry and key. And a person the team issuer no
//! longer signs in gets no code and so performs no act, while a governance token they already hold
//! reads and revokes a Grant, which only tightens, until it expires.

use serde_json::{Value, json};

use crate::database::testing::allowed;
use crate::platform::testing::TEAM_ISSUER;

use super::clients::{CLI, STATE, VERIFIER};
use super::governed::{ACTS, PERFORM, REVOKE_GRANT};
use super::team::{MEMBER, teamed};
use super::tokens::{badly_signed, signed_with_public_key, unsigned};
use super::vault::{key_id, sealed};
use super::{Answer, Call, Key, Platformed, query_value, session_cookie};

impl Platformed {
    /// That `answer` refused the team sign-in for its token, and nothing came of it.
    async fn refused_for_its_token(&self, answer: &Answer) {
        assert_eq!(
            answer.location(),
            format!("/console/{}/?refused=provider", self.project)
        );
        assert_eq!(session_cookie(answer), None);
        assert_eq!(self.count("person").await, 0);
        assert_eq!(self.count("claimed_admin").await, 0);
        assert_eq!(self.count("console_session").await, 0);
    }

    /// The status of performing, with `token`, an act that waits for a sign-in the team issuer
    /// never answers with a code.
    async fn performed_without_code(&self, token: &str) -> u16 {
        // An act asked with their token waits for a sign-in that never comes back with a code.
        let entering = json!({"kind": "enter_credential", "connector": "notes"});
        let asked = Call::new("POST", ACTS, &[&self.project])
            .json(&entering)
            .with_token(token);
        let asked = self.send(asked).await;
        assert_eq!(
            asked.status,
            201,
            "{}",
            String::from_utf8_lossy(&asked.body)
        );
        let act = asked.json()["id"].as_str().unwrap().to_owned();
        let denied = self
            .denied_by_the_issuer(&[("issuer", TEAM_ISSUER), ("act", &act)])
            .await;
        assert_eq!(query_value(&denied, "code"), None);
        let ticket = asked.json()["ticket"].as_str().unwrap().to_owned();
        let sealed = sealed(&key_id(&self.project), &ticket);
        let payload = json!({"sealed": sealed, "code": "no-code-came", "code_verifier": VERIFIER});
        let perform = Call::new("POST", PERFORM, &[&self.project, &act])
            .json(&payload)
            .with_token(token);
        self.send(perform).await.status
    }

    /// The id of a Grant the project holds.
    async fn seeded_grant(&self) -> String {
        allowed(&self.database, &self.project).await;
        sqlx::query_scalar("SELECT id::text FROM tool_grant")
            .fetch_one(&self.database.admin)
            .await
            .unwrap()
    }

    /// The status of revoking the Grant `grant` with the governance token `token`.
    async fn revokes(&self, token: &str, grant: &str) -> u16 {
        let call = Call::new("POST", REVOKE_GRANT, &[&self.project, grant])
            .json(&json!({}))
            .with_token(token);
        self.send(call).await.status
    }

    /// The team issuer's return to the callback for `CLI`'s sign-in `extra` starts, refusing it with
    /// `error=access_denied` and no code: where the browser is sent then.
    async fn denied_by_the_issuer(&self, extra: &[(&str, &str)]) -> String {
        let started = self.client_start(CLI, extra).await;
        let query = format!("?state={}&error=access_denied", started.state);
        let call = Call {
            query: &query,
            ..Call::new("GET", "/v1/sign-in/callback", &[]).with_cookie(Some(started.cookie))
        };
        self.send(call).await.location().to_owned()
    }
}

#[tokio::test]
async fn a_team_token_with_a_bad_signature_alg_none_or_an_algorithm_switched_to_hs256_is_refused_in_postgres()
 {
    let (platform, _) = teamed().await;
    let forgeries: [&dyn Fn(Value) -> String; 3] = [
        &|claims| badly_signed(&platform.key, &claims),
        &|claims| unsigned(&claims),
        &|claims| signed_with_public_key(&platform.key, &claims),
    ];
    for forged in forgeries {
        let answer = platform.team_sign_in(MEMBER, forged).await;
        platform.refused_for_its_token(&answer).await;
    }
}

#[tokio::test]
async fn a_team_token_from_another_issuer_for_another_audience_expired_or_signed_with_a_rotated_out_key_is_refused_in_postgres()
 {
    let (platform, _) = teamed().await;
    let rotated_out = Key::new("2025-01-key");
    let changes: [fn(&mut Value); 3] = [
        |claims| claims["iss"] = json!("https://team.evil.example"),
        |claims| claims["aud"] = json!("xor-acme"),
        |claims| {
            let issued = claims["iat"].as_i64().unwrap();
            claims["iat"] = json!(issued - 7200);
            claims["exp"] = json!(issued - 3600);
        },
    ];
    for change in changes {
        let answer = platform
            .team_sign_in(MEMBER, |mut claims| {
                change(&mut claims);
                platform.key.sign(&claims)
            })
            .await;
        platform.refused_for_its_token(&answer).await;
    }
    let answer = platform
        .team_sign_in(MEMBER, |claims| rotated_out.sign(&claims))
        .await;
    platform.refused_for_its_token(&answer).await;
}

#[tokio::test]
async fn a_person_the_team_issuer_no_longer_signs_in_performs_no_act_and_keeps_their_token_only_until_it_expires_in_postgres()
 {
    let (platform, _) = teamed().await;
    let token = platform.team_token(MEMBER).await;
    // Disabled at the team issuer: it signs them in no more, at its authorization endpoint or, once
    // a code was given, at its token endpoint.
    let denied = platform
        .denied_by_the_issuer(&[("issuer", TEAM_ISSUER), ("login_hint", MEMBER)])
        .await;
    assert_eq!(
        query_value(&denied, "error").as_deref(),
        Some("access_denied")
    );
    assert_eq!(query_value(&denied, "code"), None);
    let started = platform
        .client_start(CLI, &[("issuer", TEAM_ISSUER), ("login_hint", MEMBER)])
        .await;
    let refused = platform
        .callback(Some(started.cookie), &started.state)
        .await;
    assert_eq!(
        query_value(refused.location(), "state").as_deref(),
        Some(STATE)
    );
    assert_eq!(query_value(refused.location(), "code"), None);
    let perform = platform.performed_without_code(&token).await;
    assert_eq!(perform, 403);
    assert_eq!(platform.governs(&token).await, 200, "it still reads");
    let grant = platform.seeded_grant().await;
    assert_eq!(
        platform.revokes(&token, &grant).await,
        200,
        "and it revokes a Grant"
    );
    sqlx::query(
        "UPDATE governance_token SET issued_at = issued_at - interval '1 hour', expires_at = now()",
    )
    .execute(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(platform.governs(&token).await, 401);
    assert_eq!(platform.revokes(&token, &grant).await, 401);
}
