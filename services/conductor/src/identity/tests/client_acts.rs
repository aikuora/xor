//! Admin acts asked with a governance token: answered without a sign-in, since the client sends
//! its person to `authorize` with the act, which signs them in again now at their own issuer; then
//! performed once, within 5 minutes, by a governance token of the same person, with the one-time
//! code of that sign-in through the token's client and the verifier of its challenge.

use serde_json::{Value, json};

use super::clients::{CLI, Client, STATE, VERIFIER, WEB, asking};
use super::governed::{ACTS, ADMIN, PERFORM};
use super::vault::{key_id, sealed};
use super::{Answer, Call, ISSUER, OTHER_ISSUER, Platformed, platformed, query_value};

/// What entering `notes`' credential is asked with.
fn entering() -> Value {
    json!({"kind": "enter_credential", "connector": "notes"})
}

/// An act asked with a governance token: the token, and the act as answered.
struct TokenAct {
    token: String,
    act: Value,
}

impl TokenAct {
    fn id(&self) -> String {
        self.act["id"].as_str().unwrap().to_owned()
    }

    /// What performing it carries: its sealed credential, and `code` with `verifier`.
    fn payload(&self, project: &str, (code, verifier): (&str, &str)) -> Value {
        let ticket = self.act["ticket"].as_str().unwrap();
        json!({"sealed": sealed(&key_id(project), ticket), "code": code, "code_verifier": verifier})
    }
}

impl Platformed {
    /// Entering `notes`' credential, asked with `token`.
    async fn asked_with_token(&self, token: &str) -> TokenAct {
        let call = Call::new("POST", ACTS, &[&self.project])
            .json(&entering())
            .with_token(token);
        let answer = self.send(call).await;
        assert_eq!(
            answer.status,
            201,
            "{}",
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(answer.cookie("__Host-xor_sign_in"), None);
        TokenAct {
            token: token.to_owned(),
            act: answer.json(),
        }
    }

    /// The callback's answer once `subject` signed in again through `client` for `act`, the
    /// client naming another issuer than theirs, with the ID token's claims changed by `change`.
    async fn act_returned(
        &self,
        (client, act): (Client, &str),
        subject: &str,
        change: impl FnOnce(&mut Value),
    ) -> Answer {
        let extra = [("issuer", OTHER_ISSUER), ("act", act)];
        let started = self.client_start(client, &extra).await;
        assert!(started.url.starts_with(&format!("{ISSUER}/authorize")));
        assert_eq!(
            query_value(&started.url, "prompt").as_deref(),
            Some("login")
        );
        assert_eq!(query_value(&started.url, "max_age").as_deref(), Some("0"));
        self.returned(started, subject, change).await
    }

    /// The code `client` got back from the sign-in its person made again for `act`.
    async fn act_code(&self, client: Client, act: &str) -> String {
        let back = self.act_returned((client, act), ADMIN, |_| {}).await;
        assert_eq!(
            query_value(back.location(), "state").as_deref(),
            Some(STATE)
        );
        query_value(back.location(), "code").unwrap()
    }

    /// The status of performing `act` with `token` and `payload`.
    async fn performed_with(&self, token: &str, act: &str, payload: &Value) -> u16 {
        let call = Call::new("POST", PERFORM, &[&self.project, act])
            .json(payload)
            .with_token(token);
        self.send(call).await.status
    }

    /// A governance token issued to `CLI` for `subject`, named a project admin by redeeming an
    /// invitation the superuser made, through that client's sign-in.
    async fn invited_token(&self, subject: &str) -> String {
        let invitation = "0f9e8d7c-6b5a-4e3d-9c2b-1a0f9e8d7c6b";
        sqlx::query(
            "INSERT INTO invitation (project_id, token_hash, role)
             VALUES ($1::uuid, sha256(convert_to($2, 'UTF8')), 'project_admin')",
        )
        .bind(&self.project)
        .bind(invitation)
        .execute(&self.database.admin)
        .await
        .unwrap();
        let extra = [("issuer", ISSUER), ("invitation", invitation)];
        let started = self.client_start(CLI, &extra).await;
        let back = self.returned(started, subject, |_| {}).await;
        let code = query_value(back.location(), "code").unwrap();
        let traded = self.trade_code(CLI, &code, VERIFIER).await;
        traded.json()["access_token"].as_str().unwrap().to_owned()
    }
}

#[tokio::test]
async fn an_act_asked_with_a_governance_token_is_performed_once_with_the_code_of_its_own_sign_in_in_postgres()
 {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    let token = platform.governance_token(CLI, ADMIN).await;
    let asked = platform.asked_with_token(&token).await;
    assert_eq!(asked.act.get("authorization_url"), None);
    assert_eq!(asked.act["key"], key_id(&platform.project));
    let id = asked.id();
    let alone = json!({"sealed": asked.payload(&platform.project, ("", ""))["sealed"]});
    assert_eq!(platform.performed_with(&token, &id, &alone).await, 403);
    let code = platform.act_code(CLI, &id).await;
    // An act's code is never traded for a governance token.
    assert_eq!(platform.trade_code(CLI, &code, VERIFIER).await.status, 400);
    let payload = asked.payload(&platform.project, (&code, VERIFIER));
    let call = Call::new("POST", PERFORM, &[&platform.project, &id])
        .json(&payload)
        .with_token(&asked.token);
    let performed = platform.send(call).await;
    assert_eq!(performed.status, 200);
    assert_eq!(
        performed.json(),
        json!({"id": id, "kind": "enter_credential", "state": "performed", "revocation_id": null})
    );
    assert_eq!(platform.performed_with(&token, &id, &payload).await, 403);
}

#[tokio::test]
async fn an_act_asked_with_a_governance_token_is_refused_with_the_token_alone_another_acts_or_clients_code_or_to_anyone_else_in_postgres()
 {
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    let cli = platform.governance_token(CLI, ADMIN).await;
    let web = platform.governance_token(WEB, ADMIN).await;
    let (first, second) = (
        platform.asked_with_token(&cli).await,
        platform.asked_with_token(&cli).await,
    );
    let (first_id, second_id) = (first.id(), second.id());
    // Only the client whose token asked an act signs its person in again for it.
    let theirs = platform
        .authorize(&asking(WEB, &[("act", &first_id)]))
        .await;
    assert_eq!(
        query_value(theirs.location(), "reason").as_deref(),
        Some("act")
    );
    let first_code = platform.act_code(CLI, &first_id).await;
    let second_code = platform.act_code(CLI, &second_id).await;
    let sign_in_code = platform.code(CLI, ADMIN).await;
    let project = platform.project.clone();
    let wrong = "a".repeat(43);
    for (token, code, verifier) in [
        (&cli, second_code.as_str(), VERIFIER),
        (&cli, sign_in_code.as_str(), VERIFIER),
        (&cli, first_code.as_str(), wrong.as_str()),
        (&web, first_code.as_str(), VERIFIER),
    ] {
        let payload = first.payload(&project, (code, verifier));
        assert_eq!(
            platform.performed_with(token, &first_id, &payload).await,
            403
        );
    }
    let other = platform.invited_token("second-admin").await;
    let payload = first.payload(&project, (&first_code, VERIFIER));
    assert_eq!(
        platform.performed_with(&other, &first_id, &payload).await,
        404
    );
    let by_session = Call::new("POST", PERFORM, &[&project, &first_id])
        .console_json(&payload)
        .with_cookie(Some(session));
    assert_eq!(platform.send(by_session).await.status, 404);
    assert_eq!(
        platform.performed_with(&cli, &first_id, &payload).await,
        200
    );
    let payload = second.payload(&project, (&second_code, VERIFIER));
    assert_eq!(
        platform.performed_with(&cli, &second_id, &payload).await,
        200
    );
}

#[tokio::test]
async fn an_act_asked_with_a_governance_token_is_refused_once_its_sign_in_is_stale_older_or_someone_elses_in_postgres()
 {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    let token = platform.governance_token(CLI, ADMIN).await;
    let asked = platform.asked_with_token(&token).await;
    let id = asked.id();
    let older = platform
        .act_returned((CLI, &id), ADMIN, |claims| {
            claims["auth_time"] = json!(claims["auth_time"].as_i64().unwrap() - 3600);
        })
        .await;
    let someone_else = platform
        .act_returned((CLI, &id), "someone-else", |_| {})
        .await;
    for back in [older, someone_else] {
        assert!(back.location().starts_with(CLI.redirect));
        assert_eq!(
            query_value(back.location(), "reason").as_deref(),
            Some("act")
        );
        assert_eq!(query_value(back.location(), "code"), None);
    }
    let code = platform.act_code(CLI, &id).await;
    // Six minutes pass since the sign-in made for it.
    sqlx::query(
        "UPDATE act SET created_at = created_at - interval '6 minutes',
                        auth_time = auth_time - interval '6 minutes'",
    )
    .execute(&platform.database.admin)
    .await
    .unwrap();
    let payload = asked.payload(&platform.project, (&code, VERIFIER));
    assert_eq!(platform.performed_with(&token, &id, &payload).await, 403);
}
