//! Connectors' credentials against conductor's own migrations in PostgreSQL 18, entered and
//! revoked through the platform API's admin acts as `conductor serve` serves them, with a fake of
//! `vault` that keeps its credential contract. Each attack the security zones name has its own
//! test, named as the attack.

mod models;

use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::database::testing::{until, until_one_waits};
use crate::identity::tests::governed::{ADMIN, CONNECTORS, MODEL_PROVIDERS, REVOCATION, governed};
use crate::identity::tests::vault::{key_id, sealed};
use crate::identity::tests::{Answer, Platformed, platformed};

/// Asks to enter `connector`'s credential as `session` and signs in again for it: the act.
async fn entering(platform: &Platformed, session: &str, connector: &str) -> Value {
    let body = json!({"kind": "enter_credential", "connector": connector});
    let asked = platform.ask(session, &body).await;
    assert_eq!(asked.status, 201);
    platform.reauthenticate(&asked, ADMIN).await;
    asked.json()
}

/// Performs the act `act` with `payload`.
async fn entered(platform: &Platformed, session: &str, act: &Value, payload: &Value) -> Answer {
    platform
        .perform(session, act["id"].as_str().unwrap(), payload)
        .await
}

/// The act's own sealed credential.
fn own(act: &Value) -> Value {
    sealed(
        act["key"].as_str().unwrap(),
        act["ticket"].as_str().unwrap(),
    )
}

/// Whether any row of any table of conductor holds `text`.
async fn stored_anywhere(platform: &Platformed, text: &str) -> bool {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name::text FROM information_schema.tables
         WHERE table_schema = 'public' AND table_type = 'BASE TABLE'",
    )
    .fetch_all(&platform.database.admin)
    .await
    .unwrap();
    for table in tables {
        let query =
            format!("SELECT count(*) FROM \"{table}\" t WHERE t::text LIKE '%' || $1 || '%'");
        let found: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(query))
            .bind(text)
            .fetch_one(&platform.database.admin)
            .await
            .unwrap();
        if found > 0 {
            return true;
        }
    }
    false
}

#[tokio::test]
async fn a_credential_entered_never_appears_in_clear_in_any_answer_or_table_in_postgres() {
    let (platform, session) = models::declared().await;
    let act = entering(&platform, &session, "notes").await;
    let payload = json!({"sealed": own(&act)});
    let answer = entered(&platform, &session, &act, &payload).await;
    assert_eq!(answer.status, 200);
    let model_key = platform
        .enter_model(&session, "anthropic", "anthropic")
        .await;
    assert_eq!(model_key.status, 200);
    let sealed = &payload["sealed"];
    let connectors = platform
        .read(&session, CONNECTORS, &[&platform.project])
        .await;
    assert_eq!(connectors.json()["connectors"][0]["state"], "live");
    let providers = platform
        .read(&session, MODEL_PROVIDERS, &[&platform.project])
        .await;
    assert_eq!(providers.json()["model_providers"][0]["key"], "entered");
    for secret in [&sealed["ciphertext"], &sealed["enc"]] {
        let secret = secret.as_str().unwrap();
        for read in [&answer, &model_key, &connectors, &providers] {
            assert!(!String::from_utf8_lossy(&read.body).contains(secret));
        }
        assert!(!stored_anywhere(&platform, secret).await, "{secret}");
    }
    // conductor writes no logs: the only copies left its hands for vault, which keeps them sealed.
    let held = platform.vault.0.lock().unwrap();
    assert_eq!(held.stored.len(), 2);
}

#[tokio::test]
async fn after_a_credential_is_revoked_no_call_is_recorded_and_waiting_and_queued_runs_fail_in_postgres()
 {
    let (platform, session) = governed().await;
    // Each made before the next, as `sandbox` takes the oldest queued run first.
    let running = platform.running_run().await;
    let (waiting, _) = platform.waiting_run().await;
    let queued = platform.queued_run().await;
    let revoked = platform.revoke_credential(&session, "notes").await;
    assert_eq!(revoked.status, 200);
    let revocation = revoked.json()["revocation_id"].as_str().unwrap().to_owned();
    for run in [&queued, &waiting] {
        let (state, output) = platform.run_state(run).await;
        assert_eq!(state, "failed");
        assert!(output.unwrap().contains("credential"), "{run}");
    }
    let mut failed = platform.entries("run.finished").await;
    failed.sort();
    let mut expected = vec![
        (Some(queued.clone()), None, Some(revocation.clone())),
        (Some(waiting.clone()), None, Some(revocation.clone())),
    ];
    expected.sort();
    assert_eq!(failed, expected);
    assert_eq!(platform.record(&running).await.status, 409);
    assert_eq!(platform.entries("external_call").await.len(), 0);
    assert!(
        !platform
            .vault
            .holds(&platform.project, "connector", "notes")
    );
    let connectors = platform
        .read(&session, CONNECTORS, &[&platform.project])
        .await;
    assert_eq!(connectors.json()["connectors"][0]["state"], "revoked");
    let accepted = platform.tool_call("add_note").await;
    let run = accepted.json()["id"].as_str().unwrap().to_owned();
    platform.hand_out().await.unwrap();
    let decided = platform.ask_call(&run, 1, "notes.create").await.json();
    assert_eq!(decided["reason"], "credential_revoked");
    assert_eq!(platform.record(&run).await.status, 409);
    assert_eq!(platform.entries("external_call").await.len(), 0);
    assert_eq!(
        platform.revoke_credential(&session, "notes").await.status,
        404
    );
}

#[tokio::test]
async fn a_revocations_delete_never_deletes_a_credential_entered_meanwhile_in_postgres() {
    let (platform, session) = governed().await;
    platform.vault.answer_delete(Some(500));
    let revoked = platform.revoke_credential(&session, "notes").await;
    let revocation = revoked.json()["revocation_id"].as_str().unwrap().to_owned();
    platform.vault.answer_delete(None);
    // The next entry's credential is kept in vault, and vault's answer waits, so it is not
    // recorded live yet when the revocation's delete is asked again.
    platform.vault.hold_store_answers();
    let read = AtomicBool::new(false);
    let stored = || platform.vault.store_waits();
    let entering = platform.enter(&session, "notes");
    let reading = async {
        until(stored).await;
        let values = [platform.project.as_str(), revocation.as_str()];
        let answer = platform.read(&session, REVOCATION, &values).await;
        read.store(true, Ordering::SeqCst);
        answer
    };
    let answering = async {
        until(stored).await;
        until_one_waits(&platform.database, || read.load(Ordering::SeqCst)).await;
        platform.vault.answer_stores();
    };
    let (entered, state, ()) = tokio::join!(entering, reading, answering);
    assert_eq!(entered.status, 200);
    assert_eq!(state.json()["state"], "confirmed");
    assert!(
        platform
            .vault
            .holds(&platform.project, "connector", "notes")
    );
    let connectors = platform
        .read(&session, CONNECTORS, &[&platform.project])
        .await;
    assert_eq!(connectors.json()["connectors"][0]["state"], "live");
}

#[tokio::test]
async fn a_credential_entered_with_a_spent_ticket_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    let first = entering(&platform, &session, "notes").await;
    let spent = json!({"sealed": own(&first)});
    assert_eq!(
        entered(&platform, &session, &first, &spent).await.status,
        200
    );
    let second = entering(&platform, &session, "notes").await;
    assert_eq!(
        entered(&platform, &session, &second, &spent).await.status,
        409
    );
    // Even named by the act it was issued for, a ticket `vault` already spent is refused.
    let ticket = second["ticket"].as_str().unwrap().to_owned();
    platform.vault.0.lock().unwrap().spent.insert(ticket);
    let own_ticket = json!({"sealed": own(&second)});
    assert_eq!(
        entered(&platform, &session, &second, &own_ticket)
            .await
            .status,
        409
    );
    assert_eq!(platform.vault.sent("PUT").len(), 2);
    assert_eq!(platform.entries("credential.entered").await.len(), 1);
}

#[tokio::test]
async fn a_credential_sealed_for_another_projects_key_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    let act = entering(&platform, &session, "notes").await;
    let other = key_id("7a1c3e5f-0000-4000-8000-000000000002");
    let elsewhere = json!({"sealed": sealed(&other, act["ticket"].as_str().unwrap())});
    assert_eq!(
        entered(&platform, &session, &act, &elsewhere).await.status,
        422
    );
    assert_eq!(platform.rows("connector_credential").await, 0);
    assert_eq!(
        entered(&platform, &session, &act, &json!({"sealed": own(&act)}))
            .await
            .status,
        200
    );
}

#[tokio::test]
async fn several_credentials_entered_at_once_are_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    let act = entering(&platform, &session, "notes").await;
    for payload in [
        json!({"sealed": [own(&act), own(&act)]}),
        json!({"sealed": own(&act), "also": own(&act)}),
        json!([{"sealed": own(&act)}, {"sealed": own(&act)}]),
    ] {
        assert_eq!(
            entered(&platform, &session, &act, &payload).await.status,
            400,
            "{payload}"
        );
    }
    assert_eq!(platform.vault.sent("PUT").len(), 0);
    assert_eq!(platform.rows("connector_credential").await, 0);
}

#[tokio::test]
async fn a_malformed_credential_entered_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    let act = entering(&platform, &session, "notes").await;
    let mut format = own(&act);
    format["format"] = json!(2);
    let mut enc = own(&act);
    enc["enc"] = json!("not base64url!");
    let mut missing = own(&act);
    missing.as_object_mut().unwrap().remove("ciphertext");
    for sealed in [format, enc] {
        let payload = json!({"sealed": sealed});
        assert_eq!(
            entered(&platform, &session, &act, &payload).await.status,
            400,
            "{payload}"
        );
    }
    let payload = json!({"sealed": missing});
    assert_eq!(
        entered(&platform, &session, &act, &payload).await.status,
        400
    );
    assert_eq!(platform.rows("connector_credential").await, 0);
}

#[tokio::test]
async fn an_oversized_credential_entered_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    let act = entering(&platform, &session, "notes").await;
    let mut large = own(&act);
    large["ciphertext"] = json!("A".repeat(protocol::SEALED_MAX_BYTES + 1));
    let payload = json!({"sealed": large});
    assert_eq!(
        entered(&platform, &session, &act, &payload).await.status,
        413
    );
    assert_eq!(platform.rows("connector_credential").await, 0);
}

#[tokio::test]
async fn conductor_never_asks_vault_for_a_credential_in_postgres() {
    let (platform, session) = governed().await;
    let running = platform.running_run().await;
    assert_eq!(platform.record(&running).await.status, 201);
    platform.revoke_credential(&session, "notes").await;
    let project = &platform.project;
    let entry = format!("/v1/projects/{project}/credentials/connector/notes");
    assert_eq!(
        platform.vault.sent("GET"),
        vec![format!("/v1/projects/{project}/key")]
    );
    assert_eq!(platform.vault.sent("PUT"), vec![entry.clone()]);
    assert_eq!(platform.vault.sent("DELETE"), vec![entry]);
    assert!(
        platform.vault.sent("POST").is_empty(),
        "conductor asked to open a credential"
    );
}

#[tokio::test]
async fn an_entry_asked_while_vault_cannot_be_reached_keeps_no_act_in_postgres() {
    let platform = crate::identity::tests::platformed_with(|mut platform| {
        platform.vault = crate::vault::VaultApi::new(
            crate::platform::testing::local("http://127.0.0.1:1"),
            "conductor-key",
        );
        platform
    })
    .await;
    let session = platform.admin(ADMIN).await;
    let body = json!({"kind": "enter_credential", "connector": "notes"});
    assert_eq!(platform.ask(&session, &body).await.status, 502);
    let acts: i64 = sqlx::query_scalar("SELECT count(*) FROM act")
        .fetch_one(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(acts, 0);
}
