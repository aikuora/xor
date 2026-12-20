//! Console's sessions: in which project a session counts, how long, and that signing out ends it.

use serde_json::json;

use super::governed::notes;
use super::{Call, ISSUER, platformed, platformed_with, project, session_cookie, stored};
use crate::identity::Lifetime;
use crate::platform::testing::{ORIGIN, console};

const SUBJECT: &str = "248289761001";
const SIGN_OUT: &str = "/v1/projects/{project_id}/sign-out";

#[tokio::test]
async fn a_session_is_its_persons_in_its_project_in_postgres() {
    let platform = platformed().await;
    let answer = platform
        .sign_in(ISSUER, SUBJECT, Some(&platform.invitation.clone()))
        .await;
    let value = answer.cookie("__Host-xor_session").unwrap();
    assert!(answer.cookies().contains(&format!(
        "__Host-xor_session={value}; Path=/; Max-Age=43200; HttpOnly; Secure; SameSite=Strict"
    ).as_str()));
    let read = platform
        .session(&platform.project, session_cookie(&answer))
        .await;
    assert_eq!(read.status, 200);
    let person = read.json();
    assert_eq!(person["project_id"], platform.project.as_str());
    assert_eq!(person["issuer"], ISSUER);
    assert_eq!(person["subject"], SUBJECT);
    let (id, name): (String, String) = sqlx::query_as(
        "SELECT person.id::text, project.name FROM person JOIN project USING (project_id)",
    )
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(person["person_id"], id.as_str());
    assert_eq!(person["project_name"], name.as_str());
    let tokens: (String, Option<String>) =
        sqlx::query_as("SELECT id_token, access_token FROM console_session")
            .fetch_one(&platform.database.admin)
            .await
            .unwrap();
    assert_eq!(tokens.1.as_deref(), Some("provider-access"));
    for set in answer.cookies() {
        assert!(!set.contains(&tokens.0), "no token reaches the browser");
    }
    assert!(!String::from_utf8_lossy(&answer.body).contains("provider-access"));
}

#[tokio::test]
async fn a_session_of_one_project_is_refused_in_another_in_postgres() {
    let platform = platformed().await;
    let cookie = platform.admin(SUBJECT).await;
    let (other, _) = project(&platform.router, &platform.operator, "acme-billing").await;
    stored(&platform.database, &other).await;
    let elsewhere = platform.session(&other, Some(cookie.clone())).await;
    assert_eq!(elsewhere.status, 401);
    // The same random value, its project part changed to the other project's.
    let changed = cookie.replace(&platform.project, &other);
    assert_ne!(changed, cookie);
    assert_eq!(
        platform.session(&other, Some(changed.clone())).await.status,
        401
    );
    assert_eq!(
        platform
            .session(&platform.project, Some(changed))
            .await
            .status,
        401
    );
    let unparsed = format!("__Host-xor_session={}", platform.project);
    assert_eq!(
        platform
            .session(&platform.project, Some(unparsed))
            .await
            .status,
        401
    );
    assert_eq!(platform.session(&platform.project, None).await.status, 401);
    assert_eq!(
        platform
            .session(&platform.project, Some(cookie))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn a_session_is_refused_after_sign_out_in_postgres() {
    let platform = platformed().await;
    let cookie = platform.admin(SUBJECT).await;
    let project = [platform.project.as_str()];
    let call = || Call::new("POST", SIGN_OUT, &project).console_json(&json!({}));
    for (origin, media, status) in [
        (None, Some("application/json"), 403),
        (Some("https://evil.example"), Some("application/json"), 403),
        (Some(ORIGIN), Some("text/plain"), 415),
    ] {
        let refused = Call {
            origin,
            content_type: media,
            ..call().with_cookie(Some(cookie.clone()))
        };
        assert_eq!(platform.send(refused).await.status, status);
    }
    assert_eq!(platform.send(call()).await.status, 401);
    let out = platform
        .send(call().with_cookie(Some(cookie.clone())))
        .await;
    assert_eq!(out.status, 204);
    assert_eq!(
        out.cookies(),
        ["__Host-xor_session=; Path=/; Max-Age=0; HttpOnly; Secure; SameSite=Strict"]
    );
    assert_eq!(platform.count("console_session").await, 0);
    assert_eq!(
        platform
            .session(&platform.project, Some(cookie.clone()))
            .await
            .status,
        401
    );
    let again = platform.send(call().with_cookie(Some(cookie))).await;
    assert_eq!(again.status, 401);
}

#[tokio::test]
async fn an_expired_session_is_refused_in_postgres() {
    let platform = platformed().await;
    let cookie = platform.admin(SUBJECT).await;
    sqlx::query("UPDATE console_session SET expires_at = now() - interval '1 second'")
        .execute(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(
        platform
            .session(&platform.project, Some(cookie))
            .await
            .status,
        401
    );
}

#[tokio::test]
async fn an_expired_session_keeps_no_token_once_a_session_opens_in_postgres() {
    let platform = platformed().await;
    platform.admin(SUBJECT).await;
    sqlx::query("UPDATE console_session SET expires_at = now() - interval '1 second'")
        .execute(&platform.database.admin)
        .await
        .unwrap();
    let answer = platform.sign_in(ISSUER, SUBJECT, None).await;
    assert!(session_cookie(&answer).is_some());
    let sessions: Vec<bool> = sqlx::query_scalar("SELECT expires_at > now() FROM console_session")
        .fetch_all(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(sessions, [true], "only the new session is kept");
}

#[tokio::test]
async fn a_session_lasts_the_configured_lifetime_in_postgres() {
    let lifetime = Lifetime::new(90).unwrap();
    let platform = platformed_with(|mut platform| {
        platform.console = console(lifetime);
        platform
    })
    .await;
    let answer = platform
        .sign_in(ISSUER, SUBJECT, Some(&platform.invitation.clone()))
        .await;
    let set = answer
        .cookies()
        .into_iter()
        .find(|set| set.starts_with("__Host-xor_session="))
        .unwrap()
        .to_owned();
    assert!(set.contains("; Max-Age=90;"), "{set}");
    let lasts: i64 = sqlx::query_scalar(
        "SELECT round(extract(epoch FROM expires_at - created_at))::bigint FROM console_session",
    )
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(lasts, 90);
}

#[tokio::test]
async fn a_session_of_someone_no_longer_a_project_admin_is_refused_in_postgres() {
    let platform = platformed().await;
    let cookie = platform.admin(SUBJECT).await;
    // Only the database's owner could remove the role; conductor's role cannot.
    sqlx::query("DELETE FROM project_admin")
        .execute(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(
        platform
            .session(&platform.project, Some(cookie))
            .await
            .status,
        403
    );
}

#[tokio::test]
async fn someone_no_longer_a_project_admin_is_refused_asking_or_performing_an_act_in_postgres() {
    let platform = platformed().await;
    let cookie = platform.admin(SUBJECT).await;
    platform
        .deploy(&notes("api.notes.example", "Adds a note."))
        .await;
    let waiting = platform.waiting(&cookie).await;
    let approving = json!({
        "kind": "approve_changes",
        "version_id": waiting["version_id"],
        "manifest_hash": waiting["manifest_hash"]
    });
    let asked = platform.ask(&cookie, &approving).await;
    assert_eq!(asked.status, 201);
    platform.reauthenticate(&asked, SUBJECT).await;
    // Only the database's owner could remove the role; conductor's role cannot.
    sqlx::query("DELETE FROM project_admin")
        .execute(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(platform.ask(&cookie, &approving).await.status, 403);
    let act = asked.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(
        platform.perform(&cookie, &act, &json!({})).await.status,
        403
    );
    let grants: i64 = sqlx::query_scalar("SELECT count(*) FROM tool_grant")
        .fetch_one(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(grants, 0);
}
