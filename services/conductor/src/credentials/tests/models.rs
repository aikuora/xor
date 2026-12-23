//! Declared model providers' keys, entered and revoked through the platform API's admin acts as
//! `conductor serve` serves them, with a fake of `vault` that keeps its credential contract. Each
//! attack the security zones name has its own test, named as the attack.

use serde_json::{Value, json};

use crate::identity::tests::governed::{ADMIN, MODEL_PROVIDERS, REVOCATION};
use crate::identity::tests::modelled::agents;
use crate::identity::tests::vault::sealed_model;
use crate::identity::tests::{Platformed, platformed};

/// An act's row: its kind, the provider's name and kind it is about, its person, and whether it
/// was performed.
type ActRow = (String, Option<String>, Option<String>, Option<String>, bool);

/// A project whose admin approved a version declaring `agents()`'s providers, before any key is
/// entered: the platform and the admin's governance token.
pub async fn declared() -> (Platformed, String) {
    let platform = platformed().await;
    let governing = platform.admin(ADMIN).await;
    platform.deploy(&agents()).await;
    assert_eq!(platform.approve_newest(&governing).await.status, 200);
    (platform, governing)
}

/// Each declared provider as `governing` reads them, as its name, kind and where its key stands.
async fn keys(platform: &Platformed, governing: &str) -> Vec<(String, String, String)> {
    let answer = platform
        .read(governing, MODEL_PROVIDERS, &[&platform.project])
        .await;
    assert_eq!(answer.status, 200);
    answer.json()["model_providers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|each| {
            let text = |field: &str| each[field].as_str().unwrap().to_owned();
            (text("name"), text("kind"), text("key"))
        })
        .collect()
}

fn key(name: &str, kind: &str, state: &str) -> (String, String, String) {
    (name.to_owned(), kind.to_owned(), state.to_owned())
}

/// Each model key's row, as its name, kind, whether it is live and whether it was deleted.
async fn model_rows(platform: &Platformed) -> Vec<(String, String, bool, bool)> {
    sqlx::query_as(
        "SELECT connector, kind, revoked_at IS NULL, deleted_at IS NOT NULL
         FROM connector_credential WHERE purpose = 'model' ORDER BY entered_at, id",
    )
    .fetch_all(&platform.database.admin)
    .await
    .unwrap()
}

#[tokio::test]
async fn entering_and_revoking_a_model_key_are_acts_after_reauthentication_recorded_with_their_person_in_postgres()
 {
    let (platform, governing) = declared().await;
    let person = Some(platform.person_id(ADMIN).await);
    let body = json!({"kind": "enter_credential", "purpose": "model",
                      "provider": {"name": "anthropic", "kind": "anthropic"}});
    let asked = platform.ask(&governing, &body).await;
    assert_eq!(asked.status, 201);
    let act = asked.json();
    let id = act["id"].as_str().unwrap();
    let ticket = act["ticket"].as_str().unwrap();
    let payload =
        json!({"sealed": sealed_model(act["key"].as_str().unwrap(), ticket, "anthropic")});
    assert_eq!(platform.perform(&governing, id, &payload).await.status, 403);
    assert_eq!(platform.vault.sent("PUT"), Vec::<String>::new());
    platform.reauthenticate(&asked, ADMIN).await;
    assert_eq!(platform.perform(&governing, id, &payload).await.status, 200);
    let revoked = platform
        .revoke_model(&governing, "anthropic", "anthropic")
        .await;
    assert_eq!(revoked.status, 200);
    let revocation = revoked.json()["revocation_id"].as_str().map(str::to_owned);
    let acts: Vec<ActRow> = sqlx::query_as(
        "SELECT kind, connector, provider_kind, person_id::text, performed_at IS NOT NULL
             FROM act WHERE provider_kind IS NOT NULL ORDER BY created_at",
    )
    .fetch_all(&platform.database.admin)
    .await
    .unwrap();
    let model = |kind: &str| {
        let provider = (Some("anthropic".to_owned()), Some("anthropic".to_owned()));
        (
            kind.to_owned(),
            provider.0,
            provider.1,
            person.clone(),
            true,
        )
    };
    assert_eq!(
        acts,
        [model("enter_credential"), model("revoke_credential")]
    );
    assert_eq!(
        platform.entries("credential.entered").await,
        [(None, person.clone(), None)]
    );
    assert_eq!(
        platform.entries("credential.revoked").await,
        [(None, person, revocation)]
    );
}

#[tokio::test]
async fn a_key_entered_for_a_name_whose_live_key_is_another_kind_revokes_the_old_one_at_once_in_postgres()
 {
    let (platform, governing) = declared().await;
    assert_eq!(
        platform
            .enter_model(&governing, "anthropic", "anthropic")
            .await
            .status,
        200
    );
    assert_eq!(
        platform
            .enter_model(&governing, "anthropic", "openai")
            .await
            .status,
        200
    );
    assert_eq!(
        model_rows(&platform).await,
        [
            ("anthropic".to_owned(), "anthropic".to_owned(), false, true),
            ("anthropic".to_owned(), "openai".to_owned(), true, false),
        ]
    );
    let revoked = platform.entries("credential.revoked").await;
    assert_eq!(revoked.len(), 1);
    let revocation = revoked[0].2.clone().unwrap();
    let values = [platform.project.as_str(), revocation.as_str()];
    let state = platform.read(&governing, REVOCATION, &values).await;
    assert_eq!(state.json()["state"], "confirmed");
    assert!(
        platform
            .vault
            .holds(&platform.project, "model", "anthropic")
    );
    assert_eq!(
        keys(&platform, &governing).await,
        [
            key("anthropic", "anthropic", "revoked"),
            key("openai", "openai", "needed")
        ]
    );
}

#[tokio::test]
async fn a_model_key_sealed_for_another_kind_or_none_is_refused_in_postgres() {
    let (platform, governing) = declared().await;
    let other = platform
        .enter_model_sealed(&governing, ("anthropic", "anthropic"), "openai")
        .await;
    assert_eq!(other.status, 422);
    let body = json!({"kind": "enter_credential", "purpose": "model",
                      "provider": {"name": "anthropic", "kind": "anthropic"}});
    let none = platform
        .act(&governing, &body, |act| {
            let key = act["key"].as_str().unwrap();
            json!({"sealed": crate::identity::tests::vault::sealed(key, act["ticket"].as_str().unwrap())})
        })
        .await;
    assert_eq!(none.status, 422);
    assert_eq!(platform.vault.sent("PUT"), Vec::<String>::new());
    assert_eq!(model_rows(&platform).await, Vec::new());
}

#[tokio::test]
async fn each_declared_model_provider_is_listed_with_where_its_key_stands_in_postgres() {
    let (platform, governing) = declared().await;
    assert_eq!(
        keys(&platform, &governing).await,
        [
            key("anthropic", "anthropic", "needed"),
            key("openai", "openai", "needed")
        ]
    );
    platform
        .enter_model(&governing, "anthropic", "anthropic")
        .await;
    let listed = platform
        .read(&governing, MODEL_PROVIDERS, &[&platform.project])
        .await;
    let entered: &Value = &listed.json()["model_providers"][0];
    assert_eq!(
        entered["entered_by"],
        platform.person_id(ADMIN).await.as_str()
    );
    assert!(entered["credential_id"].is_string());
    let deployed = platform.deploy(&agents()).await;
    assert_eq!(
        deployed["model_providers"],
        json!([
            {"name": "anthropic", "kind": "anthropic", "key": "entered"},
            {"name": "openai", "kind": "openai", "key": "needed"}
        ])
    );
    platform
        .revoke_model(&governing, "anthropic", "anthropic")
        .await;
    assert_eq!(
        keys(&platform, &governing).await,
        [
            key("anthropic", "anthropic", "revoked"),
            key("openai", "openai", "needed")
        ]
    );
    assert_eq!(
        platform
            .revoke_model(&governing, "anthropic", "anthropic")
            .await
            .status,
        404
    );
}
