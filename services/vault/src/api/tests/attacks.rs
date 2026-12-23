//! The credentials attacks vault itself defends, through its credential API: several credentials
//! at once (attack 4), a credential sealed for another project, connector, purpose, issuer or
//! ticket, a replayed one or one in clear (attack 6), and a malformed or oversized one (attack 7).
//! Each refusal is an answer the contract declares, and nothing refused is stored.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::{Purpose, SEALED_MAX_BYTES, SIGNED_REQUEST_MAX_CHARS};
use serde_json::{Value, json};

use crate::database::testing::{OTHER_PROJECT, PROJECT};

use super::{
    CONDUCTOR_KEY, DELETE, For, ISSUER, ISSUER_SEGMENT, Stack, connector, key, notes, open,
    open_with, sealed, signed, stack, store, ticket,
};

const NOTES: [&str; 3] = [PROJECT, "connector", "notes"];

/// How many sealed credentials `stack`'s database keeps.
async fn kept(stack: &Stack) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM sealed_credential")
        .fetch_one(&stack.database.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn several_credentials_at_once_are_refused_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let both = json!([
        notes(&key, PROJECT, &ticket(1), "first-key"),
        notes(&key, PROJECT, &ticket(2), "second-key")
    ]);
    assert_eq!(store(&stack.vault, NOTES, &both).await, 400);
    let mut doubled = notes(&key, PROJECT, &ticket(3), "first-key");
    doubled["also"] = notes(&key, PROJECT, &ticket(4), "second-key");
    assert_eq!(store(&stack.vault, NOTES, &doubled).await, 400);
    let asked = json!([
        {"request": signed(&connector(PROJECT, "notes"))},
        {"request": signed(&connector(PROJECT, "billing"))}
    ]);
    assert_eq!(open_with(&stack.vault, &asked).await.0, 400);
    assert_eq!(kept(&stack).await, 0);
}

#[tokio::test]
async fn a_credential_sealed_for_another_project_is_refused_in_postgres() {
    let stack = stack().await;
    let other_key = key(&stack.vault, OTHER_PROJECT).await;
    let key = key(&stack.vault, PROJECT).await;
    let for_other = notes(&key, OTHER_PROJECT, &ticket(1), "a-key");
    assert_eq!(store(&stack.vault, NOTES, &for_other).await, 422);
    let with_other_key = notes(&other_key, PROJECT, &ticket(2), "a-key");
    assert_eq!(store(&stack.vault, NOTES, &with_other_key).await, 422);
    assert_eq!(kept(&stack).await, 0);
}

#[tokio::test]
async fn a_credential_sealed_for_another_connector_or_purpose_is_refused_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    for (n, purpose, name) in [
        (1, Purpose::Connector, "billing"),
        (2, Purpose::OidcClient, "notes"),
    ] {
        let sealing = For {
            project: PROJECT,
            purpose,
            name,
            kind: None,
            ticket: &ticket(n),
        };
        let body = sealed(&key, &sealing, &ticket(n), "a-key");
        assert_eq!(store(&stack.vault, NOTES, &body).await, 422, "{name}");
    }
    assert_eq!(kept(&stack).await, 0);
}

#[tokio::test]
async fn an_oidc_client_secret_sealed_for_another_issuer_is_refused_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let sealing = For {
        project: PROJECT,
        purpose: Purpose::OidcClient,
        name: "https://other.example",
        kind: None,
        ticket: &ticket(1),
    };
    let body = sealed(&key, &sealing, &ticket(1), "client-secret");
    let path = [PROJECT, "oidc-client", ISSUER_SEGMENT];
    assert_eq!(store(&stack.vault, path, &body).await, 422);
    assert_eq!(
        open(&stack.vault, &super::oidc_client(PROJECT, ISSUER))
            .await
            .0,
        404
    );
}

#[tokio::test]
async fn a_credential_sealed_with_another_ticket_is_refused_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let sealing = For {
        project: PROJECT,
        purpose: Purpose::Connector,
        name: "notes",
        kind: None,
        ticket: &ticket(1),
    };
    let body = sealed(&key, &sealing, &ticket(2), "a-key");
    assert_eq!(store(&stack.vault, NOTES, &body).await, 422);
    assert_eq!(kept(&stack).await, 0);
}

#[tokio::test]
async fn a_replayed_sealed_credential_is_refused_even_after_its_deletion_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let older = notes(&key, PROJECT, &ticket(1), "older-key");
    assert_eq!(store(&stack.vault, NOTES, &older).await, 201);
    assert_eq!(store(&stack.vault, NOTES, &older).await, 409);
    let newer = notes(&key, PROJECT, &ticket(2), "newer-key");
    assert_eq!(store(&stack.vault, NOTES, &newer).await, 204);
    assert_eq!(store(&stack.vault, NOTES, &older).await, 409);
    let deleted = stack
        .vault
        .call_as(&DELETE, &NOTES, Some(CONDUCTOR_KEY), None)
        .await
        .unwrap();
    assert_eq!(deleted.status, 204);
    assert_eq!(store(&stack.vault, NOTES, &older).await, 409);
    assert_eq!(store(&stack.vault, NOTES, &newer).await, 409);
    assert_eq!(kept(&stack).await, 0);
}

#[tokio::test]
async fn a_credential_in_clear_is_refused_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    for body in [json!("a-key-in-clear"), json!({"secret": "a-key-in-clear"})] {
        assert_eq!(store(&stack.vault, NOTES, &body).await, 400, "{body}");
    }
    let mut unsealed = notes(&key, PROJECT, &ticket(1), "a-key");
    unsealed["ciphertext"] = URL_SAFE_NO_PAD.encode("a-key-in-clear-here").into();
    assert_eq!(store(&stack.vault, NOTES, &unsealed).await, 422);
    assert_eq!(kept(&stack).await, 0);
}

/// `body` with `part` set to `value`.
fn with(body: &Value, part: &str, value: Value) -> Value {
    let mut changed = body.clone();
    match value {
        Value::Null => changed.as_object_mut().unwrap().remove(part),
        value => changed
            .as_object_mut()
            .unwrap()
            .insert(part.to_owned(), value),
    };
    changed
}

#[tokio::test]
async fn a_malformed_sealed_credential_is_refused_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let body = notes(&key, PROJECT, &ticket(1), "a-key");
    for (part, value) in [
        ("format", json!(2)),
        ("key", json!("key-1")),
        ("ticket", json!("ticket-1")),
        ("enc", json!("not base64url!")),
        ("enc", json!(URL_SAFE_NO_PAD.encode([1; 31]))),
        ("ciphertext", json!("")),
        ("ciphertext", Value::Null),
    ] {
        let malformed = with(&body, part, value);
        assert_eq!(store(&stack.vault, NOTES, &malformed).await, 400, "{part}");
    }
    for path in [
        ["not-a-project", "connector", "notes"],
        [PROJECT, "models", "notes"],
        [PROJECT, "connector", "two%20words"],
    ] {
        assert_eq!(store(&stack.vault, path, &body).await, 400, "{path:?}");
    }
    for asked in [
        json!({"purpose": "connector"}),
        json!({}),
        json!({"request": 1}),
    ] {
        assert_eq!(open_with(&stack.vault, &asked).await.0, 400, "{asked}");
    }
    assert_eq!(kept(&stack).await, 0);
}

#[tokio::test]
async fn an_oversized_sealed_credential_is_refused_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let padding = "A".repeat(SEALED_MAX_BYTES);
    let oversized = with(
        &notes(&key, PROJECT, &ticket(1), "a-key"),
        "ciphertext",
        json!(padding),
    );
    assert_eq!(store(&stack.vault, NOTES, &oversized).await, 413);
    let mut asked = connector(PROJECT, "notes");
    asked["path"] = format!("/{}", "\u{1d11e}".repeat(1023)).into();
    asked["endpoint"] = "e".repeat(64).into();
    assert_eq!(
        open(&stack.vault, &asked).await.0,
        404,
        "the longest request is read, and finds nothing sealed"
    );
    let over = json!({"request": "A".repeat(SIGNED_REQUEST_MAX_CHARS + 1024)});
    assert_eq!(open_with(&stack.vault, &over).await.0, 413);
    assert_eq!(kept(&stack).await, 0);
}
