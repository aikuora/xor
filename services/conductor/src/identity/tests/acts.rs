//! Admin acts: asked for first and answered with a sign-in that asks the person to authenticate
//! again, then performed once, by the same session, within 5 minutes of that sign-in.

use serde_json::{Value, json};

use super::governed::{ACTS, ADMIN as SUBJECT, PERFORM, notes};
use super::vault::{key_id, sealed};
use super::{Answer, Call, ISSUER, OTHER_ISSUER, Platformed, platformed, query_value, started};
use crate::platform::testing::ORIGIN;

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
async fn approving_newest(platform: &Platformed, session: &str) -> Value {
    platform
        .deploy(&notes("api.notes.example", "Adds a note."))
        .await;
    let waiting = platform.waiting(session).await;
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

/// A project admin's session and an act it asked for.
struct Asked {
    session: String,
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

async fn ask(platform: &Platformed, session: &str, body: &Value) -> Answer {
    let call = Call::new("POST", ACTS, &[&platform.project]).console_json(body);
    platform
        .send(call.with_cookie(Some(session.to_owned())))
        .await
}

async fn asked(platform: &Platformed, kind: &str) -> Asked {
    let session = platform.admin(SUBJECT).await;
    asked_with(platform, session, &body(kind)).await
}

async fn asked_with(platform: &Platformed, session: String, body: &Value) -> Asked {
    let answer = ask(platform, &session, body).await;
    assert_eq!(
        answer.status,
        201,
        "{}",
        String::from_utf8_lossy(&answer.body)
    );
    Asked { session, answer }
}

/// The provider's return for the act's sign-in, with `claims` changed by `change`.
async fn reauthenticate(
    platform: &Platformed,
    asked: &Asked,
    change: impl FnOnce(&mut Value),
) -> Answer {
    let started = started(&asked.answer);
    let mut claims = platform.claims(ISSUER, SUBJECT, &started.nonce).await;
    change(&mut claims);
    platform.hands_out(platform.key.sign(&claims));
    platform
        .callback(Some(started.cookie), &started.state)
        .await
}

async fn perform(platform: &Platformed, session: &str, act: &str) -> Answer {
    perform_with(platform, session, act, &json!({})).await
}

async fn perform_with(platform: &Platformed, session: &str, act: &str, payload: &Value) -> Answer {
    let call = Call::new("POST", PERFORM, &[&platform.project, act]).console_json(payload);
    platform
        .send(call.with_cookie(Some(session.to_owned())))
        .await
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
    let payload =
        json!({"sealed": sealed(&key_id(&platform.project), act["ticket"].as_str().unwrap())});
    let url = act["authorization_url"].as_str().unwrap();
    assert_eq!(query_value(url, "prompt").as_deref(), Some("login"));
    assert_eq!(query_value(url, "max_age").as_deref(), Some("0"));
    assert!(asked.answer.cookie("__Host-xor_sign_in").is_some());
    let id = asked.id();
    assert_eq!(
        perform_with(&platform, &asked.session, &id, &payload)
            .await
            .status,
        403
    );
    let returned = reauthenticate(&platform, &asked, |_| {}).await;
    assert_eq!(
        returned.location(),
        format!("/console/{}/?act={id}", platform.project)
    );
    assert_eq!(returned.cookie("__Host-xor_session"), None);
    let performed = perform_with(&platform, &asked.session, &id, &payload).await;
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
        perform(&platform, &asked.session, &asked.id()).await.status,
        200
    );
    assert_eq!(
        perform(&platform, &asked.session, &asked.id()).await.status,
        409
    );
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
    assert!(returned.location().ends_with("?refused=act"));
    let without = asked_again(&platform, &asked).await;
    let returned = reauthenticate(&platform, &without, |claims| {
        claims.as_object_mut().unwrap().remove("auth_time");
    })
    .await;
    assert!(returned.location().ends_with("?refused=act"));
    for act in [asked.id(), without.id()] {
        assert_eq!(perform(&platform, &asked.session, &act).await.status, 403);
    }
}

/// Another act of the same session.
async fn asked_again(platform: &Platformed, asked: &Asked) -> Asked {
    let answer = ask(platform, &asked.session, &body("approve_changes")).await;
    Asked {
        session: asked.session.clone(),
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
        perform(&platform, &asked.session, &asked.id()).await.status,
        403
    );
}

#[tokio::test]
async fn an_act_performed_by_another_session_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(SUBJECT).await;
    let approving = approving_newest(&platform, &session).await;
    let asked = asked_with(&platform, session, &approving).await;
    reauthenticate(&platform, &asked, |_| {}).await;
    // The same person, in a second browser.
    let other = platform.sign_in(ISSUER, SUBJECT, None).await;
    let other = super::session_cookie(&other).unwrap();
    assert_eq!(perform(&platform, &other, &asked.id()).await.status, 404);
    let unknown = "7a1c3e5f-0000-4000-8000-0000000000ff";
    assert_eq!(
        perform(&platform, &asked.session, unknown).await.status,
        404
    );
    assert_eq!(perform(&platform, &asked.session, "nope").await.status, 404);
    assert_eq!(
        perform(&platform, &asked.session, &asked.id()).await.status,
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
    assert!(returned.location().ends_with("?refused=act"));
    assert_eq!(
        perform(&platform, &asked.session, &asked.id()).await.status,
        403
    );
}

#[tokio::test]
async fn an_acts_reauthentication_ignores_any_issuer_sent_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(SUBJECT).await;
    let mut body = body("approve_changes");
    body["issuer"] = json!(OTHER_ISSUER);
    let answer = ask(&platform, &session, &body).await;
    assert_eq!(answer.status, 201);
    let url = answer.json()["authorization_url"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(url.starts_with(&format!("{ISSUER}/authorize?")), "{url}");
}

#[tokio::test]
async fn an_act_asked_with_a_wrong_or_missing_origin_or_a_body_not_json_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(SUBJECT).await;
    let project = [platform.project.as_str()];
    let body = body("approve_changes");
    for (origin, media, status) in [
        (None, Some("application/json"), 403),
        (Some("https://evil.example"), Some("application/json"), 403),
        (Some(ORIGIN), None, 415),
        (Some(ORIGIN), Some("text/plain"), 415),
    ] {
        let call = Call {
            origin,
            content_type: media,
            ..Call::new("POST", ACTS, &project)
                .console_json(&body)
                .with_cookie(Some(session.clone()))
        };
        assert_eq!(
            platform.send(call).await.status,
            status,
            "{origin:?} {media:?}"
        );
    }
    let unknown = ask(&platform, &session, &json!({"kind": "drop_project"})).await;
    assert_eq!(unknown.status, 400);
    let call = Call::new("POST", ACTS, &project).console_json(&body);
    assert_eq!(platform.send(call).await.status, 401);
    let act = asked_again(
        &platform,
        &Asked {
            session: session.clone(),
            answer: unknown,
        },
    )
    .await
    .id();
    let values = [platform.project.as_str(), act.as_str()];
    let perform = Call {
        origin: Some("https://evil.example"),
        ..Call::new("POST", PERFORM, &values)
            .console_json(&json!({}))
            .with_cookie(Some(session))
    };
    assert_eq!(platform.send(perform).await.status, 403);
}

#[tokio::test]
async fn an_act_performed_with_another_acts_reauthentication_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(SUBJECT).await;
    let approving = approving_newest(&platform, &session).await;
    let first = asked_with(&platform, session.clone(), &approving).await;
    let second = asked_with(&platform, session.clone(), &approving).await;
    let returned = reauthenticate(&platform, &first, |_| {}).await;
    assert!(
        returned
            .location()
            .ends_with(&format!("?act={}", first.id()))
    );
    assert_eq!(perform(&platform, &session, &second.id()).await.status, 403);
    assert_eq!(platform.grants(&session).await.len(), 0);
    assert_eq!(perform(&platform, &session, &first.id()).await.status, 200);
    assert_eq!(platform.grants(&session).await.len(), 1);
}

#[tokio::test]
async fn an_act_asked_without_what_it_is_about_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(SUBJECT).await;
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
        assert_eq!(ask(&platform, &session, &body).await.status, 400, "{body}");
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
    let session = platform.admin(SUBJECT).await;
    let entering = asked_with(&platform, session.clone(), &body("enter_credential")).await;
    reauthenticate(&platform, &entering, |_| {}).await;
    let ticket = entering.json_act()["ticket"].as_str().unwrap().to_owned();
    let sealed = sealed(&key_id(&platform.project), &ticket);
    for payload in [
        json!({}),
        json!({"sealed": null}),
        json!({"sealed": sealed, "issuer": ISSUER}),
    ] {
        let answer = perform_with(&platform, &session, &entering.id(), &payload).await;
        assert_eq!(answer.status, 400, "{payload}");
    }
    live_credential(&platform).await;
    let revoking = asked_with(&platform, session.clone(), &body("revoke_credential")).await;
    reauthenticate(&platform, &revoking, |_| {}).await;
    let carrying = json!({"sealed": sealed});
    assert_eq!(
        perform_with(&platform, &session, &revoking.id(), &carrying)
            .await
            .status,
        400
    );
    assert_eq!(platform.vault.sent("PUT").len(), 0);
    assert_eq!(platform.vault.sent("DELETE").len(), 0);
}
