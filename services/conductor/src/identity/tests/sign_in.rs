//! Starting a governance client's sign-in and the provider's return: who may start one, which
//! return completes it, and who is let in. A refused start sends the browser back to the client;
//! a return that finds no sign-in of its browser sends it nowhere.

use serde_json::json;

use super::clients::{CLI, STATE};
use super::{Answer, Call, ISSUER, OTHER_ISSUER, Platformed, platformed};

const SUBJECT: &str = "248289761001";
const STRANGER: &str = "stranger-7";

/// The record's refusals of sign-ins, with the issuer and subject each names.
async fn refusals(platform: &Platformed) -> Vec<(Option<String>, Option<String>, Option<String>)> {
    sqlx::query_as(
        "SELECT issuer, subject, run_id::text FROM record_entry WHERE kind = 'sign_in.refused'",
    )
    .fetch_all(&platform.database.admin)
    .await
    .unwrap()
}

/// How many sign-ins are kept.
async fn sign_ins(platform: &Platformed) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM sign_in")
        .fetch_one(&platform.database.admin)
        .await
        .unwrap()
}

/// That `answer` sent the browser back to `CLI` refused for `reason`, with no code and no cookie.
fn denied(answer: &Answer, reason: &str) {
    assert_eq!(answer.status, 303);
    assert!(
        answer.location().starts_with(CLI.redirect),
        "{}",
        answer.location()
    );
    assert_eq!(answer.back("error").as_deref(), Some("access_denied"));
    assert_eq!(answer.back("reason").as_deref(), Some(reason));
    assert_eq!(answer.back("state").as_deref(), Some(STATE));
    assert_eq!(answer.back("code"), None);
}

#[tokio::test]
async fn a_projects_providers_are_listed_without_a_credential_in_postgres() {
    let platform = platformed().await;
    let path = "/v1/projects/{project_id}/providers";
    let listed = platform
        .send(Call::new("GET", path, &[&platform.project]))
        .await;
    assert_eq!(listed.status, 200);
    assert_eq!(listed.json(), json!({"issuers": [ISSUER, OTHER_ISSUER]}));
    for unknown in ["7a1c3e5f-0000-4000-8000-0000000000ff", "nope"] {
        let missing = platform.send(Call::new("GET", path, &[unknown])).await;
        assert_eq!(missing.status, 404, "{unknown}");
    }
}

#[tokio::test]
async fn a_sign_in_asks_for_a_code_with_pkce_and_sets_its_cookie_in_postgres() {
    let platform = platformed().await;
    let answer = platform.start_at(&platform.project, ISSUER, None).await;
    assert_eq!(answer.status, 303);
    let set = answer.cookies();
    assert_eq!(set.len(), 1);
    let value = answer.cookie("__Host-xor_sign_in").unwrap();
    let (project, secret) = value.split_once('.').unwrap();
    assert_eq!(project, platform.project);
    assert!(protocol::is_uuid(secret), "{value}");
    assert_eq!(
        set[0],
        format!("__Host-xor_sign_in={value}; Path=/; Max-Age=600; HttpOnly; Secure; SameSite=Lax")
    );
    let url = answer.location();
    assert!(url.starts_with(&format!("{ISSUER}/authorize?")), "{url}");
    assert_eq!(answer.back("scope").as_deref(), Some("openid"));
    assert_eq!(
        answer.back("code_challenge_method").as_deref(),
        Some("S256")
    );
    assert_eq!(answer.back("prompt"), None);
    let kept: Vec<u8> = sqlx::query_scalar("SELECT secret_hash FROM sign_in")
        .fetch_one(&platform.database.admin)
        .await
        .unwrap();
    assert_ne!(kept, secret.as_bytes(), "only the hash is kept");
}

#[tokio::test]
async fn a_sign_in_at_an_untrusted_issuer_or_without_a_stored_secret_is_refused_in_postgres() {
    let platform = platformed().await;
    let untrusted = platform
        .start_at(&platform.project, "https://accounts.evil.example", None)
        .await;
    sqlx::query("UPDATE trusted_provider SET client_secret_stored = false WHERE issuer = $1")
        .bind(OTHER_ISSUER)
        .execute(&platform.database.admin)
        .await
        .unwrap();
    let not_stored = platform
        .start_at(&platform.project, OTHER_ISSUER, None)
        .await;
    let missing = platform
        .start_at("7a1c3e5f-0000-4000-8000-0000000000ff", ISSUER, None)
        .await;
    for answer in [&untrusted, &not_stored, &missing] {
        denied(answer, "provider");
        assert_eq!(answer.cookies(), Vec::<&str>::new());
    }
    assert_eq!(sign_ins(&platform).await, 0);
}

#[tokio::test]
async fn a_sign_in_through_a_provider_believed_only_for_its_key_set_is_refused_in_postgres() {
    let platform = platformed().await;
    platform.egress.0.lock().unwrap().keys_only = true;
    let answer = platform.start_at(&platform.project, ISSUER, None).await;
    denied(&answer, "provider");
    assert_eq!(answer.cookies(), Vec::<&str>::new());
    assert_eq!(sign_ins(&platform).await, 0);
}

#[tokio::test]
async fn a_callback_without_the_sign_in_cookie_is_refused_in_postgres() {
    let platform = platformed().await;
    let started = platform.start(ISSUER, Some(&platform.invitation)).await;
    let claims = platform.claims(ISSUER, SUBJECT, &started.nonce).await;
    platform.hands_out(platform.key.sign(&claims));
    let without = platform.callback(None, &started.state).await;
    assert_eq!(without.status, 400);
    let forged = format!(
        "__Host-xor_sign_in={}.{}",
        platform.project, platform.invitation
    );
    let other = platform.callback(Some(forged), &started.state).await;
    assert_eq!(other.status, 400);
    assert!(!other.headers.contains_key("location"));
    assert_eq!(platform.count("code").await, 0);
    // The sign-in still waits for its own browser.
    let own = platform
        .callback(Some(started.cookie), &started.state)
        .await;
    assert!(own.back("code").is_some());
}

#[tokio::test]
async fn a_replayed_state_is_refused_in_postgres() {
    let platform = platformed().await;
    let started = platform.start(ISSUER, Some(&platform.invitation)).await;
    let claims = platform.claims(ISSUER, SUBJECT, &started.nonce).await;
    platform.hands_out(platform.key.sign(&claims));
    platform.hands_out(platform.key.sign(&claims));
    let first = platform
        .callback(Some(started.cookie.clone()), &started.state)
        .await;
    assert!(first.back("code").is_some());
    assert_eq!(
        first.cookies(),
        ["__Host-xor_sign_in=; Path=/; Max-Age=0; HttpOnly; Secure; SameSite=Lax"]
    );
    let replayed = platform
        .callback(Some(started.cookie), &started.state)
        .await;
    assert_eq!(replayed.status, 400);
    assert_eq!(platform.count("code").await, 1);
}

#[tokio::test]
async fn a_mismatched_state_is_refused_in_postgres() {
    let platform = platformed().await;
    let started = platform.start(ISSUER, Some(&platform.invitation)).await;
    let claims = platform.claims(ISSUER, SUBJECT, &started.nonce).await;
    platform.hands_out(platform.key.sign(&claims));
    let other = platform.start(ISSUER, None).await;
    let mismatched = platform.callback(Some(started.cookie), &other.state).await;
    assert_eq!(mismatched.status, 400);
    assert_eq!(platform.count("code").await, 0);
    assert_eq!(platform.egress.0.lock().unwrap().exchanges.len(), 0);
}

#[tokio::test]
async fn an_expired_sign_in_is_refused_in_postgres() {
    let platform = platformed().await;
    let started = platform.start(ISSUER, Some(&platform.invitation)).await;
    let claims = platform.claims(ISSUER, SUBJECT, &started.nonce).await;
    platform.hands_out(platform.key.sign(&claims));
    // Ten minutes pass.
    sqlx::query("UPDATE sign_in SET expires_at = now() - interval '1 second'")
        .execute(&platform.database.admin)
        .await
        .unwrap();
    let late = platform
        .callback(Some(started.cookie), &started.state)
        .await;
    assert_eq!(late.status, 400);
    assert_eq!(platform.count("code").await, 0);
}

#[tokio::test]
async fn a_sign_in_of_someone_who_is_not_a_project_admin_is_refused_recorded_and_limited_in_postgres()
 {
    let platform = platformed().await;
    for _ in 0..5 {
        let refused = platform.sign_in(ISSUER, STRANGER, None).await;
        denied(&refused, "not-admin");
    }
    let limited = platform.sign_in(ISSUER, STRANGER, None).await;
    denied(&limited, "limited");
    let recorded = refusals(&platform).await;
    assert_eq!(
        recorded.len(),
        5,
        "beyond the limit, nothing more is recorded"
    );
    for entry in recorded {
        assert_eq!(
            entry,
            (Some(ISSUER.to_owned()), Some(STRANGER.to_owned()), None)
        );
    }
    assert_eq!(platform.count("person").await, 0, "no person is made");
    assert_eq!(platform.count("code").await, 0);
    // Another person is not limited by the stranger's refusals.
    let other = platform.sign_in(ISSUER, "someone-else", None).await;
    denied(&other, "not-admin");
}

#[tokio::test]
async fn a_project_admin_is_named_only_by_redeeming_an_invitation_once_in_postgres() {
    let platform = platformed().await;
    let refused = platform.sign_in(ISSUER, SUBJECT, None).await;
    denied(&refused, "not-admin");
    // Two sign-ins start with the one invitation; only the first to return redeems it.
    let first = platform.start(ISSUER, Some(&platform.invitation)).await;
    let second = platform.start(ISSUER, Some(&platform.invitation)).await;
    let claims = platform.claims(ISSUER, SUBJECT, &first.nonce).await;
    platform.hands_out(platform.key.sign(&claims));
    let redeemed = platform.callback(Some(first.cookie), &first.state).await;
    assert!(redeemed.back("code").is_some());
    let claims = platform.claims(ISSUER, STRANGER, &second.nonce).await;
    platform.hands_out(platform.key.sign(&claims));
    let late = platform.callback(Some(second.cookie), &second.state).await;
    denied(&late, "not-admin");
    assert_eq!(platform.count("project_admin").await, 1);
    // Once redeemed, the invitation starts no sign-in.
    let used = platform
        .start_at(&platform.project, ISSUER, Some(&platform.invitation))
        .await;
    denied(&used, "sign-in");
    // The project admin signs in again without it.
    let again = platform.sign_in(ISSUER, SUBJECT, None).await;
    assert!(again.back("code").is_some());
    assert_eq!(platform.count("person").await, 1);
}

#[tokio::test]
async fn the_same_subject_from_two_trusted_issuers_is_two_people_in_postgres() {
    let platform = platformed().await;
    platform.admin(SUBJECT).await;
    let other = platform.sign_in(OTHER_ISSUER, SUBJECT, None).await;
    denied(&other, "not-admin");
    let admins: Vec<(String, String)> = sqlx::query_as("SELECT issuer, subject FROM project_admin")
        .fetch_all(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(admins, [(ISSUER.to_owned(), SUBJECT.to_owned())]);
}
