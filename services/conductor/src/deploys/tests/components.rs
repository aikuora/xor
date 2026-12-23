//! The component each build sends before its result, kept with its version: stored or replaced
//! only while the version builds, in its own project, made active only with the SHA-256 its result
//! names, and answered for the version's runs once it is active.

use axum::body::{Body, to_bytes};
use axum::http::Request;
use axum::http::header::CONTENT_TYPE;
use protocol::{COMPONENT_MAX_BYTES, COMPONENT_MEDIA_TYPE};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::callers::testing::keyed;
use crate::database::testing::database;
use crate::identity::tests::governed::component;
use crate::{internal_api, platform};

use super::{COMPONENT, Deployer, KEEP, WORK, deployer, deployer_of_second, notes};

impl Deployer {
    /// The component conductor answers for `version` of `project`: its status, and its bytes when
    /// it answers one.
    async fn component_of(&self, project: &str, version: &str) -> (u16, Vec<u8>) {
        let answer = self
            .internal
            .call(&COMPONENT, &[project, version], None)
            .await
            .unwrap();
        let bytes = if answer.status == 200 {
            answer.body
        } else {
            Vec::new()
        };
        (answer.status, bytes)
    }

    /// Uploads a version and takes its build; the version's id.
    async fn building(&self) -> String {
        assert_eq!(self.upload("export {};", &self.credential).await.0, 202);
        self.next().await
    }

    /// The state of the version numbered `number`, as the deploy API answers it.
    async fn state(&self, number: u64) -> Value {
        self.read(&number.to_string()).await.1["state"].clone()
    }
}

#[tokio::test]
async fn a_component_sent_once_its_version_no_longer_builds_is_refused_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    let project = deployer.project.clone();
    let version = deployer.building().await;
    assert_eq!(
        deployer.send(&version, "\0asm an earlier compile").await,
        204
    );
    let own = component(&version);
    assert_eq!(deployer.send(&version, &own).await, 204, "replaced");
    assert_eq!(deployer.component_of(&project, &version).await.0, 404);
    let built = deployer.built(&notes("api.notes.example"), &own).await;
    assert_eq!(deployer.finish(&version, &built).await, 204);
    let kept = (200, own.into_bytes());
    assert_eq!(deployer.component_of(&project, &version).await, kept);
    assert_eq!(deployer.send(&version, "\0asm another").await, 409);
    assert_eq!(deployer.component_of(&project, &version).await, kept);
    let refused = deployer.building().await;
    let refusal = json!({"refusal": "the manifest answered differently on a second read"});
    assert_eq!(deployer.finish(&refused, &refusal).await, 204);
    assert_eq!(deployer.send(&refused, "\0asm late").await, 409);
    assert_eq!(deployer.component_of(&project, &refused).await.0, 404);
}

#[tokio::test]
async fn a_component_is_kept_and_answered_only_in_its_versions_own_project_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    let other = deployer_of_second(&database, &deployer, &json!({"name": "other"})).await;
    let active = deployer.building().await;
    assert_eq!(deployer.send(&active, &component(&active)).await, 204);
    let built = deployer
        .built(&notes("api.notes.example"), &component(&active))
        .await;
    assert_eq!(deployer.finish(&active, &built).await, 204);
    assert_eq!(deployer.component_of(&other, &active).await.0, 404);
    let building = deployer.building().await;
    let foreign = b"\0asm from another project".to_vec();
    let sent = (other.as_str(), building.as_str());
    assert_eq!(
        deployer.send_as(sent, COMPONENT_MEDIA_TYPE, foreign).await,
        409
    );
    let named = deployer
        .built(&notes("api.notes.example"), "\0asm from another project")
        .await;
    assert_eq!(deployer.finish(&building, &named).await, 409);
    assert_eq!(deployer.state(2).await, "building");
}

#[tokio::test]
async fn a_result_naming_another_components_sha256_leaves_its_version_building_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    let version = deployer.building().await;
    let manifest = notes("api.notes.example");
    let own = component(&version);
    let built = deployer.built(&manifest, &own).await;
    assert_eq!(deployer.finish(&version, &built).await, 409, "none sent");
    assert_eq!(deployer.send(&version, &own).await, 204);
    let other = deployer.built(&manifest, "\0asm another compile").await;
    assert_eq!(deployer.finish(&version, &other).await, 409);
    assert_eq!(deployer.state(1).await, "building");
    assert_eq!(deployer.next().await, version, "handed out again");
    assert_eq!(deployer.finish(&version, &built).await, 204);
    assert_eq!(deployer.state(1).await, "active");
}

#[tokio::test]
async fn component_answers_are_declared_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    let project = deployer.project.clone();
    let version = deployer.building().await;
    let at = (project.as_str(), version.as_str());
    let wasm = COMPONENT_MEDIA_TYPE;
    let octets = "application/octet-stream";
    assert_eq!(deployer.send_as(at, octets, b"\0asm".to_vec()).await, 415);
    let over = vec![0; COMPONENT_MAX_BYTES + 1];
    assert_eq!(deployer.send_as(at, wasm, over).await, 413);
    let largest = vec![0; COMPONENT_MAX_BYTES];
    assert_eq!(deployer.send_as(at, wasm, largest).await, 204);
    let nowhere = (project.as_str(), "nope");
    assert_eq!(
        deployer.send_as(nowhere, wasm, b"\0asm".to_vec()).await,
        409
    );
    assert_eq!(deployer.component_of(&project, "nope").await.0, 404);
    let manifest = notes("api.notes.example");
    let built = deployer.built(&manifest, &component(&version)).await;
    let sha256 = built["component_sha256"].as_str().unwrap();
    for invalid in [
        json!({"manifest": manifest}),
        json!({"component_sha256": sha256}),
        json!({"manifest": manifest, "component_sha256": sha256.to_uppercase()}),
        json!({"refusal": "no", "component_sha256": sha256}),
    ] {
        assert_eq!(deployer.finish(&version, &invalid).await, 400, "{invalid}");
    }
}

/// A component whose bytes stop coming before they end, as when the connection drops, is refused
/// as unread, not as too large, and nothing is kept for its version.
#[tokio::test]
async fn a_component_whose_bytes_stop_coming_is_refused_as_unread_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    let version = deployer.building().await;
    let pieces: [Result<&'static [u8], std::io::Error>; 2] = [
        Ok(b"\0asm"),
        Err(std::io::Error::other("the connection dropped")),
    ];
    let path = format!(
        "/internal/v1/projects/{}/builds/{version}/component",
        deployer.project
    );
    let request = Request::put(path)
        .header(CONTENT_TYPE, COMPONENT_MEDIA_TYPE)
        .body(Body::from_stream(futures_util::stream::iter(pieces)))
        .unwrap();
    let internal = keyed(internal_api(platform::without_vault(&database.app)));
    let answer = internal.oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let body = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    schema::declared(WORK, KEEP.method, KEEP.path, status, &body).unwrap();
    assert_eq!(status, 400);
    let built = deployer.built(&notes("api.notes.example"), "\0asm").await;
    assert_eq!(deployer.finish(&version, &built).await, 409, "nothing kept");
}
