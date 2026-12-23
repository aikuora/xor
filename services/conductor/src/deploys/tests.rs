//! Deploys against conductor's own migrations in PostgreSQL 18, through the deploy and work APIs as
//! `conductor serve` serves them, so every answer is one the contracts declare; in `components`,
//! the component each build sends and keeps with its version.

mod components;
mod isolation;

use protocol::COMPONENT_MEDIA_TYPE;
use schema::{Operation, Served};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::callers::testing::keyed;
use crate::database::testing::{Database, database, sha256};
use crate::governance::{Approved, approve_changes};
use crate::identity::tests::governed::component;
use crate::ids::{PersonId, ProjectId};
use crate::platform;
use crate::tenancy::{PgTenancy, install};
use crate::{internal_api, platform_api};

use super::{newest_agent, newest_uses};

const DEPLOY: &str = "external/deploy.openapi.json";
/// The project admin who approves a version's changes.
const APPROVER: &str = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";
const WORK: &str = "internal/work.openapi.json";
const UPLOAD: Operation = Operation {
    contract: DEPLOY,
    method: "POST",
    path: "/v1/projects/{project}/versions",
};
const READ: Operation = Operation {
    contract: DEPLOY,
    method: "GET",
    path: "/v1/projects/{project}/versions/{version}",
};
const PROJECTS: Operation = Operation {
    contract: WORK,
    method: "GET",
    path: "/internal/v1/work/projects",
};
const NEXT: Operation = Operation {
    contract: WORK,
    method: "GET",
    path: "/internal/v1/projects/{project_id}/builds/next",
};
const FINISH: Operation = Operation {
    contract: WORK,
    method: "POST",
    path: "/internal/v1/projects/{project_id}/builds/{version_id}",
};
const KEEP: Operation = Operation {
    contract: WORK,
    method: "PUT",
    path: "/internal/v1/projects/{project_id}/builds/{version_id}/component",
};
const COMPONENT: Operation = Operation {
    contract: WORK,
    method: "GET",
    path: "/internal/v1/projects/{project_id}/versions/{version_id}/component",
};

/// A project made through the operation API, the credential of the operator who made it, and a
/// deploy credential of it.
struct Deployer {
    platform: Served,
    internal: Served,
    project: String,
    operator: String,
    credential: String,
    /// The superuser's pool, which only computes SHA-256s.
    admin: PgPool,
}

async fn operation(
    platform: &Served,
    operator: &str,
    path: &str,
    values: &[&str],
    body: Option<&Value>,
) -> Value {
    let operation = Operation {
        contract: "external/operation.openapi.json",
        method: "POST",
        path,
    };
    platform
        .call_as(&operation, values, Some(operator), body)
        .await
        .unwrap()
        .json()
        .unwrap()
}

async fn deployer(database: &Database) -> Deployer {
    let operator = install(&PgTenancy::new(database.app.clone()))
        .await
        .unwrap()
        .unwrap();
    let platform = Served::start(platform_api(platform::without_vault(&database.app)))
        .await
        .unwrap();
    let internal = Served::start(keyed(internal_api(platform::without_vault(&database.app))))
        .await
        .unwrap();
    let new = json!({"name": "acme-notes", "oidc": [
        {"issuer": "https://accounts.acme.example", "client_id": "xor-acme"}
    ]});
    let made = operation(&platform, &operator, "/v1/projects", &[], Some(&new)).await;
    let project = made["id"].as_str().unwrap().to_owned();
    let path = "/v1/projects/{project}/deploy-credentials";
    let credential = operation(&platform, &operator, path, &[&project], None).await["credential"]
        .as_str()
        .unwrap()
        .to_owned();
    Deployer {
        platform,
        internal,
        project,
        operator,
        credential,
        admin: database.admin.clone(),
    }
}

fn notes(host: &str) -> String {
    json!({
        "format": 1,
        "connectors": [{"name": "notes", "host": host, "credential": {"kind": "bearer"},
            "endpoints": {"create": {"method": "POST", "path": "/notes", "effect": "write",
                "facts": {"text": {"in": "body"}}}}}],
        "tools": [{"name": "add_note", "description": "Adds a note.", "uses": ["notes.create"]}]
    })
    .to_string()
}

impl Deployer {
    async fn upload(&self, bundle: &str, credential: &str) -> (u16, Value) {
        let body = json!({"bundle": bundle});
        let answer = self
            .platform
            .call_as(&UPLOAD, &[&self.project], Some(credential), Some(&body))
            .await
            .unwrap();
        (answer.status, answer.json().unwrap_or(Value::Null))
    }

    async fn read(&self, version: &str) -> (u16, Value) {
        let answer = self
            .platform
            .call_as(
                &READ,
                &[&self.project, version],
                Some(&self.credential),
                None,
            )
            .await
            .unwrap();
        (answer.status, answer.json().unwrap_or(Value::Null))
    }

    /// Takes the next build; the id of its version.
    async fn next(&self) -> String {
        let next: Value = self
            .internal
            .call(&NEXT, &[&self.project], None)
            .await
            .unwrap()
            .json()
            .unwrap();
        next["version_id"].as_str().unwrap().to_owned()
    }

    /// Reports `result` for `version`'s build; the status of the report.
    async fn finish(&self, version: &str, result: &Value) -> u16 {
        self.internal
            .call(&FINISH, &[&self.project, version], Some(result))
            .await
            .unwrap()
            .status
    }

    /// Takes the next build and reports `result` for it; the status of the report.
    async fn build(&self, result: &Value) -> u16 {
        let version = self.next().await;
        self.finish(&version, result).await
    }

    /// Sends `component` for `version`'s build as `application/wasm`; the status.
    async fn send(&self, version: &str, component: &str) -> u16 {
        let bytes = component.as_bytes().to_vec();
        self.send_as((&self.project, version), COMPONENT_MEDIA_TYPE, bytes)
            .await
    }

    /// Sends `bytes` as `media` for the build of `version` in `project`; the status.
    async fn send_as(&self, (project, version): (&str, &str), media: &str, bytes: Vec<u8>) -> u16 {
        self.internal
            .put(&KEEP, &[project, version], media, bytes)
            .await
            .unwrap()
            .status
    }

    /// The result of a build that read `manifest` from `component`.
    async fn built(&self, manifest: &str, component: &str) -> Value {
        let sha256 = sha256(&self.admin, component.as_bytes()).await;
        json!({"manifest": manifest, "component_sha256": sha256})
    }

    /// Deploys a version whose build sends its own component and reports `manifest`; the version
    /// as the deploy API answers it.
    async fn deploy(&self, manifest: &str) -> Value {
        let (status, accepted) = self.upload("export {};", &self.credential).await;
        assert_eq!(status, 202);
        let version = self.next().await;
        assert_eq!(self.send(&version, &component(&version)).await, 204);
        let result = self.built(manifest, &component(&version)).await;
        assert_eq!(self.finish(&version, &result).await, 204);
        self.read(&accepted["version"].to_string()).await.1
    }
}

#[tokio::test]
async fn deploy_answers_are_declared_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    let (status, accepted) = deployer.upload("export {};", &deployer.credential).await;
    assert_eq!((status, accepted["version"].as_u64()), (202, Some(1)));
    let (status, building) = deployer.read("1").await;
    assert_eq!(
        (status, building["state"].as_str()),
        (200, Some("building"))
    );
    assert_eq!(building["project_admins"], 1);
    assert_eq!(deployer.read("2").await.0, 404);
    let other = "3c9e1f70-2b4d-4e8a-a1c5-7d6f0e2b9a83";
    assert_eq!(deployer.upload("export {};", other).await.0, 401);
    let big = "x".repeat(protocol::BUNDLE_MAX_BYTES + 1);
    assert_eq!(deployer.upload(&big, &deployer.credential).await.0, 413);
    let large = "x".repeat(200 * 1024);
    assert_eq!(
        deployer.upload(&large, &deployer.credential).await.0,
        202,
        "a bundle over the API's usual body limit"
    );
    sqlx::query("UPDATE deploy_credential SET expires_at = now() - interval '1 second'")
        .execute(&database.admin)
        .await
        .unwrap();
    assert_eq!(
        deployer.upload("export {};", &deployer.credential).await.0,
        401
    );
}

#[tokio::test]
async fn a_credential_of_another_project_is_not_found_in_postgres() {
    let database = database().await;
    let first = deployer(&database).await;
    let new = json!({"name": "other", "oidc": [
        {"issuer": "https://accounts.acme.example", "client_id": "xor-acme"}
    ]});
    // A second project of the same operator, with a credential of its own: neither opens the other.
    let second = deployer_of_second(&database, &first, &new).await;
    let answer = first
        .platform
        .call_as(
            &UPLOAD,
            &[&second],
            Some(&first.credential),
            Some(&json!({"bundle": "x"})),
        )
        .await
        .unwrap();
    assert_eq!(answer.status, 401);
}

async fn deployer_of_second(database: &Database, first: &Deployer, new: &Value) -> String {
    // The operator's credential is shown once, so the second project is made as the superuser.
    let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&database.admin)
        .await
        .unwrap();
    sqlx::query("INSERT INTO project (project_id, operator_id, name) SELECT $1::uuid, operator_id, $2 FROM project WHERE project_id = $3::uuid")
        .bind(&id)
        .bind(new["name"].as_str().unwrap())
        .bind(&first.project)
        .execute(&database.admin)
        .await
        .unwrap();
    id
}

#[tokio::test]
async fn builds_keep_what_waits_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    let first = deployer.deploy(&notes("api.notes.example")).await;
    assert_eq!(first["state"], "active");
    assert_eq!(first["changes"].as_array().unwrap().len(), 3);
    deployer.approve_newest(&database).await;
    let unchanged = deployer.deploy(&notes("api.notes.example")).await;
    assert_eq!(
        (unchanged["state"].as_str(), unchanged["changes"].clone()),
        (Some("active"), json!([]))
    );
    let moved = deployer.deploy(&notes("api2.notes.example")).await;
    assert_eq!(
        moved["changes"],
        json!([{"kind": "connector", "name": "notes", "host": "api2.notes.example", "credential": "bearer"}])
    );
    let mut unknown: Value = serde_json::from_str(&notes("api.notes.example")).unwrap();
    unknown["top_surprise"] = json!(true);
    let refused = deployer.deploy(&unknown.to_string()).await;
    assert_eq!(refused["state"], "refused");
    assert!(
        refused["refusal"]
            .as_str()
            .unwrap()
            .contains("top_surprise"),
        "{refused}"
    );
    let (_, accepted) = deployer.upload("export {};", &deployer.credential).await;
    assert_eq!(
        deployer
            .build(&json!({"refusal": "the manifest answered differently on a second read"}))
            .await,
        204
    );
    let (_, read) = deployer.read(&accepted["version"].to_string()).await;
    assert_eq!(
        read["refusal"],
        "the manifest answered differently on a second read"
    );
}

impl Deployer {
    /// Approves the changes of the project's newest version, as a project admin would in console.
    async fn approve_newest(&self, database: &Database) {
        let platform = platform::without_vault(&database.app);
        let project = ProjectId::parse(&self.project).unwrap();
        let newest = newest_uses(&platform.deploys, &project)
            .await
            .unwrap()
            .unwrap();
        let approved = Approved {
            version: newest.version,
            hash: newest.hash,
        };
        let person = PersonId::parse(APPROVER).unwrap();
        let acting = (&project, &person);
        approve_changes(
            &platform.governance,
            &platform.deploys,
            &platform,
            acting,
            &approved,
        )
        .await
        .unwrap();
    }

    /// The answer of a work operation, its status and its body.
    async fn work(
        &self,
        operation: &Operation<'_>,
        values: &[&str],
        body: Option<&Value>,
    ) -> (u16, Value) {
        let answer = self.internal.call(operation, values, body).await.unwrap();
        (answer.status, answer.json().unwrap_or(Value::Null))
    }
}

#[tokio::test]
async fn only_projects_with_work_are_named_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    assert_eq!(
        deployer.work(&PROJECTS, &[], None).await,
        (200, json!({"projects": []}))
    );
    deployer.upload("export {};", &deployer.credential).await;
    let some = json!({"projects": [deployer.project]});
    assert_eq!(deployer.work(&PROJECTS, &[], None).await, (200, some));
    assert_eq!(deployer.build(&json!({"refusal": "no"})).await, 204);
    assert_eq!(
        deployer.work(&PROJECTS, &[], None).await,
        (200, json!({"projects": []}))
    );
}

#[tokio::test]
async fn build_answers_are_declared_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    let project = deployer.project.as_str();
    assert_eq!(deployer.work(&NEXT, &[project], None).await.0, 204);
    deployer.upload("export {};", &deployer.credential).await;
    let (_, next) = deployer.work(&NEXT, &[project], None).await;
    let version = next["version_id"].as_str().unwrap();
    let (_, again) = deployer.work(&NEXT, &[project], None).await;
    assert_eq!(again["version_id"], version, "asking changes nothing");
    let both = json!({"manifest": "{}", "refusal": "no"});
    assert_eq!(
        deployer
            .work(&FINISH, &[project, version], Some(&both))
            .await
            .0,
        400
    );
    let refusal = json!({"refusal": "no"});
    assert_eq!(
        deployer
            .work(&FINISH, &[project, version], Some(&refusal))
            .await
            .0,
        204
    );
    assert_eq!(
        deployer
            .work(&FINISH, &[project, version], Some(&refusal))
            .await
            .0,
        409
    );
    assert_eq!(deployer.work(&NEXT, &["nope"], None).await.0, 404);
}

/// The notes project with two providers of one kind, a model on each, and an agent on one.
fn with_agent() -> String {
    let mut manifest: Value = serde_json::from_str(&notes("api.notes.example")).unwrap();
    manifest["tools"][0]["input"] =
        json!({"type": "object", "properties": {"text": {"type": "string"}}});
    manifest["providers"] = json!([
        {"name": "anthropic", "kind": "anthropic"},
        {"name": "billing", "kind": "anthropic"}
    ]);
    manifest["models"] = json!([
        {"name": "standard", "provider": "anthropic", "id": "claude-sonnet-4-5", "reasoning": "low"},
        {"name": "deep", "provider": "billing", "id": "claude-sonnet-4-5", "output": 32000}
    ]);
    manifest["agents"] = json!([{"name": "assistant", "description": "Keeps notes.",
        "instructions": "Add a note when asked to.", "model": "deep", "tools": ["add_note"]}]);
    manifest.to_string()
}

#[tokio::test]
async fn each_declared_model_provider_is_answered_needing_a_key_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    let plain = deployer.deploy(&notes("api.notes.example")).await;
    assert_eq!(plain["model_providers"], json!([]));
    let version = deployer.deploy(&with_agent()).await;
    assert_eq!(version["state"], "active", "{version}");
    assert_eq!(
        version["model_providers"],
        json!([
            {"name": "anthropic", "kind": "anthropic", "key": "needed"},
            {"name": "billing", "kind": "anthropic", "key": "needed"}
        ])
    );
    let mut ghost: Value = serde_json::from_str(&with_agent()).unwrap();
    ghost["models"][0]["provider"] = json!("ghost");
    let refused = deployer.deploy(&ghost.to_string()).await;
    assert_eq!(
        (
            refused["state"].as_str(),
            refused["model_providers"].clone()
        ),
        (Some("refused"), json!([]))
    );
    assert!(
        refused["refusal"]
            .as_str()
            .unwrap()
            .contains("`ghost`, which the manifest does not declare"),
        "{refused}"
    );
}

#[tokio::test]
async fn the_newest_version_answers_an_agent_with_its_model_and_provider_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    let platform = platform::without_vault(&database.app);
    let project = ProjectId::parse(&deployer.project).unwrap();
    assert_eq!(
        newest_agent(&platform.deploys, &project, "assistant")
            .await
            .unwrap(),
        None
    );
    deployer.deploy(&with_agent()).await;
    let found = newest_agent(&platform.deploys, &project, "assistant")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            found.model.name.as_str(),
            found.model.output,
            found.provider.name.as_str()
        ),
        ("deep", 32000, "billing")
    );
    assert_eq!(found.agent.tools, ["add_note"]);
    deployer.deploy(&notes("api.notes.example")).await;
    assert_eq!(
        newest_agent(&platform.deploys, &project, "assistant")
            .await
            .unwrap(),
        None,
        "a newer version that no longer declares it"
    );
}

/// An entry as the superuser reads it: its kind, its person, its operator, its version and its
/// outcome.
type Entry = (
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
);

/// Each entry of the deployer's project, in its order: its kind, its person, its operator, its
/// version and its outcome.
async fn recorded(database: &Database) -> Vec<[Option<String>; 5]> {
    let rows: Vec<Entry> = sqlx::query_as(
        "SELECT kind, person_id::text, operator_id::text, version_id::text, outcome
         FROM record_entry ORDER BY seq",
    )
    .fetch_all(&database.admin)
    .await
    .unwrap();
    rows.into_iter()
        .map(|(kind, person, operator, version, outcome)| {
            [Some(kind), person, operator, version, outcome]
        })
        .collect()
}

/// A text of the superuser's reading of `query`, one per row.
async fn read(database: &Database, query: &'static str) -> Vec<String> {
    sqlx::query_scalar(query)
        .fetch_all(&database.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn a_project_its_deploy_credential_and_each_version_are_recorded_with_who_made_it_in_postgres()
 {
    let database = database().await;
    let deployer = deployer(&database).await;
    deployer.deploy(&notes("api.notes.example")).await;
    deployer.upload("export {};", &deployer.credential).await;
    assert_eq!(deployer.build(&json!({"refusal": "no"})).await, 204);
    let unknown = deployer.deploy("{\"format\": 7}").await;
    assert_eq!(unknown["state"], "refused");
    let operator = read(&database, "SELECT operator_id::text FROM project").await;
    let versions = read(&database, "SELECT id::text FROM version ORDER BY number").await;
    let made = |kind: &str| {
        [
            Some(kind.to_owned()),
            None,
            operator.first().cloned(),
            None,
            None,
        ]
    };
    let about = |kind: &str, version: usize, outcome: Option<&str>| {
        let version = versions.get(version).cloned();
        [
            Some(kind.to_owned()),
            None,
            None,
            version,
            outcome.map(str::to_owned),
        ]
    };
    assert_eq!(
        recorded(&database).await,
        [
            made("project.created"),
            made("deploy_credential.issued"),
            about("version.deployed", 0, None),
            about("version.built", 0, None),
            about("version.deployed", 1, None),
            about("version.refused", 1, Some("build")),
            about("version.deployed", 2, None),
            about("version.refused", 2, Some("manifest")),
        ]
    );
}

/// Makes every entry fail, as a record that cannot be written would.
async fn entries_fail(database: &Database) {
    sqlx::raw_sql(
        "CREATE FUNCTION entry_fails() RETURNS trigger LANGUAGE plpgsql AS
             $$ BEGIN RAISE EXCEPTION 'the record cannot be written'; END $$;
         CREATE TRIGGER entry_fails BEFORE INSERT ON record_entry FOR EACH ROW
             EXECUTE FUNCTION entry_fails();",
    )
    .execute(&database.admin)
    .await
    .unwrap();
}

/// That `answer` was an internal error, which no contract declares, as a record that cannot be
/// written gives.
fn failed<T>(answer: Result<T, String>) {
    let error = answer.err().unwrap_or_default();
    assert!(error.contains("does not declare 500"), "{error}");
}

#[tokio::test]
async fn a_project_a_deploy_credential_or_a_version_whose_entry_fails_is_not_kept_in_postgres() {
    let database = database().await;
    let deployer = deployer(&database).await;
    deployer.upload("export {};", &deployer.credential).await;
    let building = deployer.next().await;
    entries_fail(&database).await;
    let operator = Some(deployer.operator.as_str());
    let new = json!({"name": "acme-other", "oidc": [
        {"issuer": "https://accounts.acme.example", "client_id": "xor-acme"}
    ]});
    let create = Operation {
        contract: "external/operation.openapi.json",
        method: "POST",
        path: "/v1/projects",
    };
    failed(
        deployer
            .platform
            .call_as(&create, &[], operator, Some(&new))
            .await,
    );
    let issue = Operation {
        path: "/v1/projects/{project}/deploy-credentials",
        ..create
    };
    let project = [deployer.project.as_str()];
    failed(
        deployer
            .platform
            .call_as(&issue, &project, operator, None)
            .await,
    );
    let bundle = json!({"bundle": "export {};"});
    let credential = Some(deployer.credential.as_str());
    failed(
        deployer
            .platform
            .call_as(&UPLOAD, &project, credential, Some(&bundle))
            .await,
    );
    let refusal = json!({"refusal": "no"});
    let values = [deployer.project.as_str(), building.as_str()];
    failed(
        deployer
            .internal
            .call(&FINISH, &values, Some(&refusal))
            .await,
    );
    for (query, kept) in [
        ("SELECT count(*)::text FROM project", "1"),
        ("SELECT count(*)::text FROM deploy_credential", "1"),
        ("SELECT string_agg(state, ' ') FROM version", "building"),
    ] {
        assert_eq!(read(&database, query).await, [kept], "{query}");
    }
}
