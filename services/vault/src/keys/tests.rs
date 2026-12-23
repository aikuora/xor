//! Project keys against vault's own migrations in PostgreSQL 18, each project seeing only its own,
//! and the master key in a real `OpenBao`'s Transit engine, in development mode, which only this
//! test runs.

use testcontainers::core::{IntoContainerPort, WaitFor};
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, GenericImage, ImageExt};

use crate::database::testing::{OTHER_PROJECT, PROJECT, database, project};

use super::adapters::openbao::OpenBaoTransit;
use super::adapters::postgres::PgKeys;
use super::domain::{PrivateKey, PublicKey, Wrapped};
use super::ports::{KeyStore, MasterKey};

#[tokio::test]
async fn project_keys_are_isolated_between_projects_in_postgres() {
    let database = database().await;
    let store = PgKeys::new(database.app.clone());
    let public = PublicKey::new([1; 32]);
    let first = store
        .keep(
            &project(PROJECT),
            &public,
            &Wrapped("vault:v1:first".to_owned()),
        )
        .await
        .unwrap();
    let second = store
        .keep(
            &project(PROJECT),
            &PublicKey::new([2; 32]),
            &Wrapped("vault:v1:second".to_owned()),
        )
        .await
        .unwrap();
    assert_eq!(first, second, "a project keeps its first key");
    assert_eq!(
        store.key(&project(PROJECT)).await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(store.key(&project(OTHER_PROJECT)).await.unwrap(), None);
    let other = store
        .keep(
            &project(OTHER_PROJECT),
            &public,
            &Wrapped("vault:v1:other".to_owned()),
        )
        .await
        .unwrap();
    assert_ne!(other.id, first.id);
}

const ROOT_TOKEN: &str = "root";
const READY: &str = "Development mode should NOT be used in production installations!";

/// `OpenBao` in development mode with Transit and the `xor-master` key, as the local run prepares
/// it; its address.
async fn openbao() -> (ContainerAsync<GenericImage>, String) {
    let container = GenericImage::new("quay.io/openbao/openbao", "2.7.4")
        .with_exposed_port(8200.tcp())
        .with_wait_for(WaitFor::message_on_stdout(READY))
        .with_env_var("BAO_DEV_ROOT_TOKEN_ID", ROOT_TOKEN)
        .with_label(
            "xor.test-owner",
            std::env::var("XOR_TEST_OWNER").unwrap_or_default(),
        )
        .start()
        .await
        .unwrap();
    let host = container.get_host().await.unwrap();
    let port = container.get_host_port_ipv4(8200).await.unwrap();
    let base = format!("http://{host}:{port}");
    let client = link::Link::new(&base).unwrap();
    for (path, body) in [
        ("/v1/sys/mounts/transit", r#"{"type":"transit"}"#),
        ("/v1/transit/keys/xor-master", "{}"),
    ] {
        let outgoing = link::Outgoing {
            method: "POST",
            path,
            bearer: Some(ROOT_TOKEN),
            body: Some(body.as_bytes().to_vec()),
        };
        let answer = client.send(outgoing).await.unwrap();
        assert!(answer.status < 300, "{path}: {}", answer.status);
    }
    (container, base)
}

#[tokio::test]
async fn the_master_key_wraps_and_unwraps_a_private_key_in_openbao() {
    let (_container, base) = openbao().await;
    let master = OpenBaoTransit::new(link::Link::new(&base).unwrap(), ROOT_TOKEN);
    let private = PrivateKey::new(vec![7; 32]);
    let wrapped = master.wrap(&private).await.unwrap();
    assert!(wrapped.0.starts_with("vault:v1:"), "{}", wrapped.0);
    assert!(
        !wrapped.0.contains("BwcH"),
        "the key shows through its wrapping"
    );
    assert_eq!(
        master.unwrap(&wrapped).await.unwrap().reveal(),
        private.reveal()
    );
    let stranger = OpenBaoTransit::new(link::Link::new(&base).unwrap(), "not-a-token");
    assert!(stranger.unwrap(&wrapped).await.is_err());
    assert!(stranger.wrap(&private).await.is_err());
}

fn get(path: &str) -> link::Outgoing<'_> {
    link::Outgoing {
        method: "GET",
        path,
        bearer: Some(ROOT_TOKEN),
        body: None,
    }
}

/// The master key is made as the local run makes it, with Transit's defaults, so it never leaves
/// `OpenBao`: not exportable, and asking for it is refused even with the root token.
#[tokio::test]
async fn the_master_key_can_never_be_exported_in_openbao() {
    let (_container, base) = openbao().await;
    let client = link::Link::new(&base).unwrap();
    let key = client
        .send(get("/v1/transit/keys/xor-master"))
        .await
        .unwrap();
    assert_eq!(key.status, 200);
    let key: serde_json::Value = serde_json::from_slice(&key.body).unwrap();
    assert_eq!(key["data"]["exportable"], false, "{key}");
    for kind in ["encryption-key", "signing-key", "hmac-key"] {
        let path = format!("/v1/transit/export/{kind}/xor-master");
        let answer = client.send(get(&path)).await.unwrap();
        assert!(answer.status >= 400, "{path}: {}", answer.status);
    }
}
