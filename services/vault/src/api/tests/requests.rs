//! Credentials attacks 1, 2 and 4 against signed requests: vault opens a credential only with a
//! request `conductor` signed, within its time, once, and only the credential its claims name.
//! Every refused request opens nothing and spends nothing, and a valid one opens afterwards.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::{REQUEST_LEEWAY_SECONDS, REQUEST_LIFETIME_SECONDS, RequestKeys};
use serde_json::{Value, json};

use crate::database::testing::{OTHER_PROJECT, PROJECT};

use super::{
    Stack, conductors_keys, connector, key, notes, open, open_with, signed, signed_by, stack,
    store, ticket,
};

const NOTES: [&str; 3] = [PROJECT, "connector", "notes"];

/// A stack whose project holds the notes connector's credential, `notes-key`.
async fn with_notes() -> Stack {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let body = notes(&key, PROJECT, &ticket(1), "notes-key");
    assert_eq!(store(&stack.vault, NOTES, &body).await, 201);
    stack
}

/// The spent requests vault keeps, in every project.
async fn spent(stack: &Stack) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM spent_request")
        .fetch_one(&stack.database.admin)
        .await
        .unwrap()
}

/// `token`'s header and claims, as JSON, and its signature.
fn parts(token: &str) -> (Value, Value, String) {
    let mut parts = token.split('.');
    let mut json = || {
        let part = URL_SAFE_NO_PAD.decode(parts.next().unwrap()).unwrap();
        serde_json::from_slice::<Value>(&part).unwrap()
    };
    let (header, claims) = (json(), json());
    (header, claims, parts.next().unwrap().to_owned())
}

fn joined(header: &Value, claims: &Value, signature: &str) -> String {
    let encoded = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
    format!("{}.{}.{signature}", encoded(header), encoded(claims))
}

/// Asks vault to open with `token`: the status, and the secret when it answered one.
async fn opening(stack: &Stack, token: &str) -> (u16, Option<String>) {
    open_with(&stack.vault, &json!({"request": token})).await
}

#[tokio::test]
async fn a_request_conductor_did_not_sign_within_its_time_opens_nothing_in_postgres() {
    let stack = with_notes().await;
    let asked = connector(PROJECT, "notes");
    let now = protocol::unix_now();
    let other_key = RequestKeys::read(&protocol::testing::key_line().unwrap()).unwrap();
    let (header, claims, signature) = parts(&signed(&asked));
    let mut altered = claims.clone();
    altered["path"] = json!("/notes/1");
    let mut unsigned = header.clone();
    unsigned["alg"] = json!("none");
    let expired = now - REQUEST_LIFETIME_SECONDS - REQUEST_LEEWAY_SECONDS - 1;
    let early = now + REQUEST_LEEWAY_SECONDS + 5;
    for (name, token) in [
        ("none at all", String::new()),
        ("another key", signed_by(&other_key, &asked, now)),
        ("altered", joined(&header, &altered, &signature)),
        ("alg none", joined(&unsigned, &claims, "")),
        ("expired", signed_by(conductors_keys(), &asked, expired)),
        ("issued later", signed_by(conductors_keys(), &asked, early)),
    ] {
        let (status, secret) = opening(&stack, &token).await;
        assert_eq!((status, secret), (403, None), "{name}");
    }
    assert_eq!(spent(&stack).await, 0, "a refused request spends nothing");
    assert_eq!(
        open(&stack.vault, &asked).await.1.as_deref(),
        Some("notes-key")
    );
}

#[tokio::test]
async fn a_request_opens_its_credential_once_in_postgres() {
    let stack = with_notes().await;
    let request = signed(&connector(PROJECT, "notes"));
    assert_eq!(
        opening(&stack, &request).await.1.as_deref(),
        Some("notes-key")
    );
    assert_eq!(opening(&stack, &request).await, (403, None));
    assert_eq!(spent(&stack).await, 1);
    let unknown = signed(&connector(PROJECT, "billing"));
    assert_eq!(opening(&stack, &unknown).await.0, 404);
    assert_eq!(
        opening(&stack, &unknown).await.0,
        403,
        "a request that found nothing is spent too"
    );
}

#[tokio::test]
async fn a_request_opens_only_what_its_claims_name_in_postgres() {
    let stack = with_notes().await;
    let other = key(&stack.vault, OTHER_PROJECT).await;
    let body = notes(&other, OTHER_PROJECT, &ticket(2), "other-key");
    let path = [OTHER_PROJECT, "connector", "notes"];
    assert_eq!(store(&stack.vault, path, &body).await, 201);
    let for_other = signed(&connector(OTHER_PROJECT, "notes"));
    assert_eq!(
        opening(&stack, &for_other).await.1.as_deref(),
        Some("other-key")
    );
    let for_billing = signed(&connector(PROJECT, "billing"));
    assert_eq!(opening(&stack, &for_billing).await, (404, None));
    let named = json!({
        "request": signed(&connector(PROJECT, "billing")),
        "connector": "notes",
        "project_id": PROJECT
    });
    assert_eq!(open_with(&stack.vault, &named).await, (400, None));
}
