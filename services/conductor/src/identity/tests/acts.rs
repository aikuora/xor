//! Admin acts: asked for first with a governance token, then performed once with the code of a
//! sign-in its client made for it, which asks the person to authenticate again, within 5 minutes of
//! that sign-in. Its rules hold whatever the act is about.

use serde_json::{Value, json};

use super::clients::{CLI, VERIFIER, asking};
use super::governed::{ACTS, ADMIN as SUBJECT, notes};
use super::vault::{key_id, sealed};
use super::{Answer, Call, ISSUER, OTHER_ISSUER, Platformed, platformed};

/// A version an approval names, which no test deploys, so performing it would be refused.
const VERSION: &str = "6f1d2c3b-4a5e-4f60-8172-93a4b5c6d7e8";
const HASH: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

/// What an act of `kind` is asked with: approving names a version, the others the `notes`
/// connector.
fn body(kind: &str) -> Value {
    if kind == "approve_changes" {
        json!({"kind": kind, "version_id": VERSION, "manifest_hash": HASH})
    } else {
        json!({"kind": kind, "connector": "notes"})
    }
}

/// Approving the changes of the version the project runs now.
async fn approving_newest(platform: &Platformed, token: &str) -> Value {
    platform
        .deploy(&notes("api.notes.example", "Adds a note."))
        .await;
    let waiting = platform.waiting(token).await;
    json!({
        "kind": "approve_changes",
        "version_id": waiting["version_id"],
        "manifest_hash": waiting["manifest_hash"]
    })
}

/// A live credential of `notes`, as the superuser inserts the fixture's.
async fn live_credential(platform: &Platformed) {
    sqlx::query(
        "INSERT INTO connector_credential (project_id, connector) VALUES ($1::uuid, 'notes')",
    )
    .bind(&platform.project)
    .execute(&platform.database.admin)
    .await
    .unwrap();
}

/// A project admin's governance token and an act it asked for.
struct Asked {
    token: String,
    answer: Answer,
}

impl Asked {
    fn json_act(&self) -> Value {
        self.answer.json()
    }

    fn id(&self) -> String {
        self.json_act()["id"].as_str().unwrap().to_owned()
    }
}

async fn asked(platform: &Platformed, kind: &str) -> Asked {
    let token = platform.admin(SUBJECT).await;
    asked_with(platform, token, &body(kind)).await
}

async fn asked_with(platform: &Platformed, token: String, body: &Value) -> Asked {
    let answer = platform.ask(&token, body).await;
    assert_eq!(
        answer.status,
        201,
        "{}",
        String::from_utf8_lossy(&answer.body)
    );
    Asked { token, answer }
}

/// The provider's return for the act's sign-in, with `claims` changed by `change`.
async fn reauthenticate(
    platform: &Platformed,
    asked: &Asked,
    change: impl FnOnce(&mut Value),
) -> Answer {
    platform
        .reauthenticate_with(&asked.id(), SUBJECT, change)
        .await
}

async fn perform(platform: &Platformed, token: &str, act: &str) -> Answer {
    platform.perform(token, act, &json!({})).await
}

#[tokio::test]
async fn an_act_is_performed_once_after_its_reauthentication_in_postgres() {
    let platform = platformed().await;
    let asked = asked(&platform, "enter_credential").await;
    let act = asked.json_act();
    assert_eq!(act["kind"], "enter_credential");
    assert!(protocol::is_uuid(act["ticket"].as_str().unwrap()));
    assert_eq!(act["key"], key_id(&platform.project));
    assert!(act["public_key"].is_string());
    assert_eq!(act.get("authorization_url"), None);
    assert_eq!(asked.answer.cookies(), Vec::<&str>::new());
    let payload =
        json!({"sealed": sealed(&key_id(&platform.project), act["ticket"].as_str().unwrap())});
    let id = asked.id();
    let early = platform.perform(&asked.token, &id, &payload).await;
    assert_eq!(early.status, 403);
    let returned = reauthenticate(&platform, &asked, |_| {}).await;
    assert!(returned.back("code").is_some(), "{}", returned.location());
    let set = returned.cookies();
    assert_eq!(
        set.len(),
        1,
        "only its sign-in's cookie is removed: {set:?}"
    );
    let performed = platform.perform(&asked.token, &id, &payload).await;
    assert_eq!(performed.status, 200);
    assert_eq!(
        performed.json(),
        json!({"id": id, "kind": "enter_credential", "state": "performed", "revocation_id": null})
    );
}

#[tokio::test]
async fn an_act_performed_twice_is_refused_in_postgres() {
    let platform = platformed().await;
    live_credential(&platform).await;
    let asked = asked(&platform, "revoke_credential").await;
    assert_eq!(asked.json_act()["ticket"], Value::Null);
    reauthenticate(&platform, &asked, |_| {}).await;
    assert_eq!(
        perform(&platform, &asked.token, &asked.id()).await.status,
        200
    );
    // Its code is spent, and a performed act has no sign-in made for it again.
    assert_eq!(
        perform(&platform, &asked.token, &asked.id()).await.status,
        403
    );
    let again = platform
        .authorize(&asking(CLI, &[("act", &asked.id())]))
        .await;
    assert_eq!(again.back("reason").as_deref(), Some("act"));
}

#[tokio::test]
async fn an_act_whose_auth_time_is_older_than_its_creation_is_refused_in_postgres() {
    let platform = platformed().await;
    let asked = asked(&platform, "approve_changes").await;
    let returned = reauthenticate(&platform, &asked, |claims| {
        let now = claims["auth_time"].as_i64().unwrap();
        claims["auth_time"] = json!(now - 3600);
    })
    .await;
    assert_eq!(returned.back("reason").as_deref(), Some("act"));
    let without = asked_again(&platform, &asked).await;
    let returned = reauthenticate(&platform, &without, |claims| {
        claims.as_object_mut().unwrap().remove("auth_time");
    })
    .await;
    assert_eq!(returned.back("reason").as_deref(), Some("act"));
    for act in [asked.id(), without.id()] {
        assert_eq!(perform(&platform, &asked.token, &act).await.status, 403);
    }
}

/// Another act asked with the same token.
async fn asked_again(platform: &Platformed, asked: &Asked) -> Asked {
    let answer = platform.ask(&asked.token, &body("approve_changes")).await;
    Asked {
        token: asked.token.clone(),
        answer,
    }
}

#[tokio::test]
async fn an_act_performed_after_five_minutes_is_refused_in_postgres() {
    let platform = platformed().await;
    let asked = asked(&platform, "approve_changes").await;
    reauthenticate(&platform, &asked, |_| {}).await;
    // Six minutes pass since the sign-in made for it.
    sqlx::query(
        "UPDATE act SET created_at = created_at - interval '6 minutes',
                        auth_time = auth_time - interval '6 minutes'",
    )
    .execute(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(
        perform(&platform, &asked.token, &asked.id()).await.status,
        403
    );
}

#[tokio::test]
async fn an_act_of_another_person_or_of_no_one_is_not_found_in_postgres() {
    let platform = platformed().await;
    let token = platform.admin(SUBJECT).await;
    let approving = approving_newest(&platform, &token).await;
    let asked = asked_with(&platform, token, &approving).await;
    reauthenticate(&platform, &asked, |_| {}).await;
    let other = platform.invited_token("second-admin").await;
    assert_eq!(perform(&platform, &other, &asked.id()).await.status, 404);
    let unknown = "7a1c3e5f-0000-4000-8000-0000000000ff";
    assert_eq!(perform(&platform, &asked.token, unknown).await.status, 404);
    assert_eq!(perform(&platform, &asked.token, "nope").await.status, 404);
    assert_eq!(
        perform(&platform, &asked.token, &asked.id()).await.status,
        200
    );
}

#[tokio::test]
async fn an_acts_reauthentication_by_someone_else_is_refused_in_postgres() {
    let platform = platformed().await;
    let asked = asked(&platform, "approve_changes").await;
    let returned = reauthenticate(&platform, &asked, |claims| {
        claims["sub"] = json!("someone-else");
    })
    .await;
    assert_eq!(returned.back("reason").as_deref(), Some("act"));
    assert_eq!(returned.back("code"), None);
    assert_eq!(
        perform(&platform, &asked.token, &asked.id()).await.status,
        403
    );
}

#[tokio::test]
async fn an_acts_reauthentication_ignores_any_issuer_sent_in_postgres() {
    let platform = platformed().await;
    let token = platform.admin(SUBJECT).await;
    let mut body = body("approve_changes");
    body["issuer"] = json!(OTHER_ISSUER);
    let asked = asked_with(&platform, token, &body).await;
    // The client names another issuer too; the sign-in is made at the person's own.
    let returned = reauthenticate(&platform, &asked, |_| {}).await;
    assert!(returned.back("code").is_some());
    let exchanged = platform.egress.0.lock().unwrap().exchanges.clone();
    assert_eq!(exchanged.last().unwrap()["issuer"], ISSUER);
}

#[tokio::test]
async fn an_act_asked_with_a_body_not_json_or_without_a_governance_token_is_refused_in_postgres() {
    let platform = platformed().await;
    let token = platform.admin(SUBJECT).await;
    let project = [platform.project.as_str()];
    let body = body("approve_changes");
    for media in [
        None,
        Some("text/plain"),
        Some("application/x-www-form-urlencoded"),
    ] {
        let call = Call {
            content_type: media,
            ..Call::new("POST", ACTS, &project)
                .json(&body)
                .with_token(&token)
        };
        assert_eq!(platform.send(call).await.status, 415, "{media:?}");
    }
    let unknown = platform.ask(&token, &json!({"kind": "drop_project"})).await;
    assert_eq!(unknown.status, 400);
    let bare = Call::new("POST", ACTS, &project).json(&body);
    assert_eq!(platform.send(bare).await.status, 401);
    let act = asked_with(&platform, token, &body).await.id();
    let values = [platform.project.as_str(), act.as_str()];
    let path = "/v1/projects/{project_id}/acts/{act_id}/perform";
    let bare = Call::new("POST", path, &values).json(&json!({}));
    assert_eq!(platform.send(bare).await.status, 401);
}

#[tokio::test]
async fn an_act_performed_with_another_acts_reauthentication_is_refused_in_postgres() {
    let platform = platformed().await;
    let token = platform.admin(SUBJECT).await;
    let approving = approving_newest(&platform, &token).await;
    let first = asked_with(&platform, token.clone(), &approving).await;
    let second = asked_with(&platform, token.clone(), &approving).await;
    let returned = reauthenticate(&platform, &first, |_| {}).await;
    let code = returned.back("code").unwrap();
    let theirs = json!({"code": code, "code_verifier": VERIFIER});
    let performed = platform.perform(&token, &second.id(), &theirs).await;
    assert_eq!(performed.status, 403);
    assert_eq!(platform.grants(&token).await.len(), 0);
    assert_eq!(perform(&platform, &token, &first.id()).await.status, 200);
    assert_eq!(platform.grants(&token).await.len(), 1);
}

#[tokio::test]
async fn an_act_asked_without_what_it_is_about_is_refused_in_postgres() {
    let platform = platformed().await;
    let token = platform.admin(SUBJECT).await;
    for body in [
        json!({"kind": "approve_changes"}),
        json!({"kind": "approve_changes", "version_id": VERSION}),
        json!({"kind": "approve_changes", "version_id": VERSION, "manifest_hash": HASH.to_uppercase()}),
        json!({"kind": "approve_changes", "version_id": "nope", "manifest_hash": HASH}),
        json!({"kind": "approve_changes", "version_id": VERSION, "manifest_hash": HASH, "connector": "notes"}),
        json!({"kind": "enter_credential"}),
        json!({"kind": "enter_credential", "version_id": VERSION, "manifest_hash": HASH}),
        json!({"kind": "enter_credential", "connector": "Notes/../x"}),
        json!({"kind": "revoke_credential", "connector": ""}),
        json!({"kind": "enter_credential", "purpose": "model"}),
        json!({"kind": "enter_credential", "provider": {"name": "anthropic", "kind": "anthropic"}}),
        json!({"kind": "enter_credential", "purpose": "connector",
               "provider": {"name": "anthropic", "kind": "anthropic"}}),
        json!({"kind": "enter_credential", "purpose": "model", "connector": "notes",
               "provider": {"name": "anthropic", "kind": "anthropic"}}),
        json!({"kind": "revoke_credential", "purpose": "model",
               "provider": {"name": "Anthropic", "kind": "anthropic"}}),
        json!({"kind": "approve_changes", "purpose": "model",
               "provider": {"name": "anthropic", "kind": "anthropic"}}),
    ] {
        assert_eq!(platform.ask(&token, &body).await.status, 400, "{body}");
    }
    let acts: i64 = sqlx::query_scalar("SELECT count(*) FROM act")
        .fetch_one(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(acts, 0);
}

#[tokio::test]
async fn an_act_performed_with_a_payload_not_its_own_is_refused_in_postgres() {
    let platform = platformed().await;
    let token = platform.admin(SUBJECT).await;
    let entering = asked_with(&platform, token.clone(), &body("enter_credential")).await;
    reauthenticate(&platform, &entering, |_| {}).await;
    let ticket = entering.json_act()["ticket"].as_str().unwrap().to_owned();
    let sealed = sealed(&key_id(&platform.project), &ticket);
    for payload in [
        json!({}),
        json!({"sealed": null}),
        json!({"sealed": sealed, "issuer": ISSUER}),
    ] {
        let answer = platform.perform(&token, &entering.id(), &payload).await;
        assert_eq!(answer.status, 400, "{payload}");
    }
    live_credential(&platform).await;
    let revoking = asked_with(&platform, token.clone(), &body("revoke_credential")).await;
    reauthenticate(&platform, &revoking, |_| {}).await;
    let carrying = json!({"sealed": sealed});
    assert_eq!(
        platform
            .perform(&token, &revoking.id(), &carrying)
            .await
            .status,
        400
    );
    assert_eq!(platform.vault.sent("PUT").len(), 0);
    assert_eq!(platform.vault.sent("DELETE").len(), 0);
}

#[tokio::test]
async fn someone_no_longer_a_project_admin_is_refused_asking_or_performing_an_act_in_postgres() {
    let platform = platformed().await;
    let token = platform.admin(SUBJECT).await;
    let approving = approving_newest(&platform, &token).await;
    let asked = asked_with(&platform, token.clone(), &approving).await;
    reauthenticate(&platform, &asked, |_| {}).await;
    // Only the database's owner could remove the role; conductor's role cannot.
    sqlx::query("DELETE FROM project_admin")
        .execute(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(platform.ask(&token, &approving).await.status, 403);
    assert_eq!(perform(&platform, &token, &asked.id()).await.status, 403);
    assert_eq!(platform.rows("tool_grant").await, 0);
}
