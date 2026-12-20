//! Model keys through the credential API: each is stored under its declared provider's name, one
//! per name whatever its kind, and opens only for `egress` (attack 2), only as the provider's
//! name and kind it was sealed for in its own project (attack 6), and never for a connector's
//! purpose nor a connector's credential for a model (attack 8), even when the names coincide.

use protocol::ProviderKind::{self, Anthropic, Openai};
use protocol::Purpose;
use serde_json::Value;

use crate::database::testing::{OTHER_PROJECT, PROJECT};

use super::{
    CONDUCTOR_KEY, CONFIGURED, DELETE, EGRESS_KEY, For, Key, OPEN, STORE, Stack, connector, key,
    model, notes, open, sealed, stack, store, ticket,
};

const MAIN: [&str; 3] = [PROJECT, "model", "main"];
const BILLING: [&str; 3] = [PROJECT, "model", "billing"];

/// `secret` sealed exactly as the key of the model provider `name` of `project`, of `kind`.
fn model_key(key: &Key, project: &str, name: &str, kind: ProviderKind, n: u8) -> Value {
    let ticket = ticket(n);
    let sealing = For {
        project,
        purpose: Purpose::Model,
        name,
        kind: Some(kind),
        ticket: &ticket,
    };
    sealed(key, &sealing, &ticket, &secret(name, kind, n))
}

/// The secret `model_key` seals for `name`, `kind` and `n`.
fn secret(name: &str, kind: ProviderKind, n: u8) -> String {
    format!("{name}-{}-key-{n}", kind.as_str())
}

/// No model key kept.
const NONE_KEPT: [(String, Option<String>); 0] = [];

/// The model keys `stack`'s database keeps, by name and kind.
async fn kept(stack: &Stack) -> Vec<(String, Option<String>)> {
    sqlx::query_as("SELECT name, kind FROM sealed_credential WHERE purpose = 'model' ORDER BY name")
        .fetch_all(&stack.database.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_model_key_is_stored_opened_for_its_kind_replaced_and_deleted_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let first = model_key(&key, PROJECT, "main", Anthropic, 1);
    assert_eq!(store(&stack.vault, MAIN, &first).await, 201);
    let asked = model(PROJECT, "main", Anthropic);
    assert_eq!(
        open(&stack.vault, &asked).await,
        (200, Some(secret("main", Anthropic, 1)))
    );
    let other_kind = model_key(&key, PROJECT, "main", Openai, 2);
    assert_eq!(store(&stack.vault, MAIN, &other_kind).await, 204);
    assert_eq!(
        kept(&stack).await,
        [("main".to_owned(), Some("openai".to_owned()))]
    );
    assert_eq!(open(&stack.vault, &asked).await, (404, None));
    assert_eq!(
        open(&stack.vault, &model(PROJECT, "main", Openai)).await,
        (200, Some(secret("main", Openai, 2)))
    );
    let deleted = stack
        .vault
        .call_as(&DELETE, &MAIN, Some(CONDUCTOR_KEY), None)
        .await
        .unwrap();
    assert_eq!(deleted.status, 204);
    assert_eq!(
        open(&stack.vault, &model(PROJECT, "main", Openai)).await.0,
        404
    );
    assert_eq!(kept(&stack).await, NONE_KEPT);
}

/// Attack 2: only `egress` opens a model key; `conductor`, a guessed key and an anonymous caller
/// are refused, the key unseen.
#[tokio::test]
async fn only_egress_opens_a_model_key_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let body = model_key(&key, PROJECT, "main", Anthropic, 1);
    assert_eq!(store(&stack.vault, MAIN, &body).await, 201);
    let asked = model(PROJECT, "main", Anthropic);
    let hidden = secret("main", Anthropic, 1);
    for (bearer, status) in [
        (Some(CONDUCTOR_KEY), 403),
        (Some("a-guess"), 401),
        (None, 401),
    ] {
        let answer = stack
            .vault
            .call_as(&OPEN, &[], bearer, Some(&asked))
            .await
            .unwrap();
        assert_eq!(answer.status, status, "{bearer:?}");
        assert!(!String::from_utf8_lossy(&answer.body).contains(&hidden));
    }
    assert_eq!(open(&stack.vault, &asked).await.1, Some(hidden));
}

/// Attack 2: only `conductor` stores or deletes a model key; `egress`, a guessed key and an
/// anonymous caller are refused, and the key stays as it was.
#[tokio::test]
async fn only_conductor_stores_or_deletes_a_model_key_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let body = model_key(&key, PROJECT, "main", Anthropic, 1);
    for (bearer, status) in [(Some(EGRESS_KEY), 403), (Some("a-guess"), 401), (None, 401)] {
        let stored = stack.vault.call_as(&STORE, &MAIN, bearer, Some(&body));
        assert_eq!(stored.await.unwrap().status, status, "{bearer:?}");
    }
    assert_eq!(kept(&stack).await, NONE_KEPT);
    assert_eq!(store(&stack.vault, MAIN, &body).await, 201);
    for (bearer, status) in [(Some(EGRESS_KEY), 403), (Some("a-guess"), 401), (None, 401)] {
        let deleted = stack.vault.call_as(&DELETE, &MAIN, bearer, None);
        assert_eq!(deleted.await.unwrap().status, status, "{bearer:?}");
    }
    assert_eq!(kept(&stack).await.len(), 1);
}

/// Attack 6: bytes sealed for another provider's name, another kind under the same name, another
/// project or a connector are not stored as this model key, nor is a model key whose object names
/// another kind than its bytes, no kind at all, or a connector's credential that names one.
#[tokio::test]
async fn a_model_key_sealed_for_another_name_kind_project_or_connector_is_refused_in_postgres() {
    let stack = stack().await;
    let other_key = key(&stack.vault, OTHER_PROJECT).await;
    let key = key(&stack.vault, PROJECT).await;
    let mut relabelled = model_key(&key, PROJECT, "main", Openai, 2);
    relabelled["kind"] = Anthropic.as_str().into();
    let mut kindless = model_key(&key, PROJECT, "main", Anthropic, 6);
    kindless.as_object_mut().unwrap().remove("kind");
    let mut connector_as_model = notes(&key, PROJECT, &ticket(7), "a-key");
    connector_as_model["kind"] = Anthropic.as_str().into();
    for (body, status, what) in [
        (
            model_key(&key, PROJECT, "billing", Anthropic, 1),
            422,
            "another name",
        ),
        (relabelled, 422, "another kind relabelled"),
        (
            model_key(&key, OTHER_PROJECT, "main", Anthropic, 3),
            422,
            "another project",
        ),
        (
            model_key(&other_key, PROJECT, "main", Anthropic, 4),
            422,
            "another project's key",
        ),
        (
            notes(&key, PROJECT, &ticket(5), "a-key"),
            400,
            "a connector's",
        ),
        (kindless, 400, "no kind"),
        (connector_as_model, 422, "a connector's, naming a kind"),
    ] {
        assert_eq!(store(&stack.vault, MAIN, &body).await, status, "{what}");
    }
    let path = [PROJECT, "connector", "main"];
    let model_as_connector = model_key(&key, PROJECT, "main", Anthropic, 8);
    assert_eq!(store(&stack.vault, path, &model_as_connector).await, 400);
    assert_eq!(kept(&stack).await, NONE_KEPT);
    assert_eq!(
        open(&stack.vault, &model(PROJECT, "main", Anthropic))
            .await
            .0,
        404
    );
}

/// Attack 6: two providers of one kind each open only their own key, and neither opens in another
/// project or as another kind under its name.
#[tokio::test]
async fn two_providers_of_one_kind_each_open_only_their_own_key_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let main = model_key(&key, PROJECT, "main", Anthropic, 1);
    let billing = model_key(&key, PROJECT, "billing", Anthropic, 2);
    assert_eq!(store(&stack.vault, MAIN, &main).await, 201);
    assert_eq!(store(&stack.vault, BILLING, &billing).await, 201);
    let swapped = model_key(&key, PROJECT, "main", Anthropic, 3);
    assert_eq!(store(&stack.vault, BILLING, &swapped).await, 422);
    for (name, n) in [("main", 1), ("billing", 2)] {
        let asked = model(PROJECT, name, Anthropic);
        assert_eq!(
            open(&stack.vault, &asked).await.1,
            Some(secret(name, Anthropic, n))
        );
        assert_eq!(
            open(&stack.vault, &model(PROJECT, name, Openai)).await.0,
            404
        );
        let elsewhere = model(OTHER_PROJECT, name, Anthropic);
        assert_eq!(open(&stack.vault, &elsewhere).await.0, 404);
    }
}

/// Attack 8: under one name, a model key and a connector's credential, the configured one
/// included, each open only for their own purpose.
#[tokio::test]
async fn a_model_key_and_a_connector_of_one_name_each_open_only_as_their_own_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let as_model = model(PROJECT, "notes", Anthropic);
    assert_eq!(open(&stack.vault, &as_model).await.0, 404);
    let model_notes = model_key(&key, PROJECT, "notes", Anthropic, 1);
    let model_path = [PROJECT, "model", "notes"];
    assert_eq!(store(&stack.vault, model_path, &model_notes).await, 201);
    let as_connector = connector(PROJECT, "notes");
    let opened = open(&stack.vault, &as_connector).await.1;
    assert_eq!(opened.as_deref(), Some(CONFIGURED));
    let connector_notes = notes(&key, PROJECT, &ticket(2), "connector-key");
    let connector_path = [PROJECT, "connector", "notes"];
    assert_eq!(
        store(&stack.vault, connector_path, &connector_notes).await,
        201
    );
    let opened = open(&stack.vault, &as_connector).await.1;
    assert_eq!(opened.as_deref(), Some("connector-key"));
    let opened = open(&stack.vault, &as_model).await.1;
    assert_eq!(opened, Some(secret("notes", Anthropic, 1)));
}

/// Attack 8: a model key never opens for a connector's purpose, and a connector's credential never
/// opens for a model.
#[tokio::test]
async fn a_model_key_and_a_connectors_credential_never_open_for_each_other_in_postgres() {
    let stack = stack().await;
    let key = key(&stack.vault, PROJECT).await;
    let main = model_key(&key, PROJECT, "main", Openai, 1);
    assert_eq!(store(&stack.vault, MAIN, &main).await, 201);
    assert_eq!(open(&stack.vault, &connector(PROJECT, "main")).await.0, 404);
    let billing = [PROJECT, "connector", "billing"];
    let sealing = For {
        project: PROJECT,
        purpose: Purpose::Connector,
        name: "billing",
        kind: None,
        ticket: &ticket(2),
    };
    let sealed_billing = sealed(&key, &sealing, &ticket(2), "billing-key");
    assert_eq!(store(&stack.vault, billing, &sealed_billing).await, 201);
    for kind in [Anthropic, Openai] {
        let asked = model(PROJECT, "billing", kind);
        assert_eq!(open(&stack.vault, &asked).await.0, 404, "{kind:?}");
    }
    let opened = open(&stack.vault, &connector(PROJECT, "billing")).await.1;
    assert_eq!(opened.as_deref(), Some("billing-key"));
    let opened = open(&stack.vault, &model(PROJECT, "main", Openai)).await.1;
    assert_eq!(opened, Some(secret("main", Openai, 1)));
}
