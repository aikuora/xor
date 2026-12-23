//! Deploy credentials and the person each deploys for, through the operation and deploy APIs as
//! `conductor serve` serves them: the operator names the person by issuer and subject, of the team
//! issuer on a team project or of a provider the project trusts, and the engine finds or adds them
//! as a sign-in does; the credential, each version deployed with it and their entries in the record
//! name them. A credential asked for with no person names no one. Each attack the security zones
//! name has its own test, named as the attack.

use serde_json::{Value, json};

use crate::identity::tests::governed::notes;
use crate::identity::tests::team::{MEMBER, teamed};
use crate::identity::tests::{Answer, Call, ISSUER, Platformed};
use crate::platform::testing::TEAM_ISSUER;

const CREDENTIALS: &str = "/v1/projects/{project}/deploy-credentials";
const UPLOAD: &str = "/v1/projects/{project}/versions";
const OPERATION: &str = "external/operation.openapi.json";
const DEPLOY: &str = "external/deploy.openapi.json";
const NOTES: &str = "api.notes.example";
/// A second operator, which nothing creates yet, inserted as the superuser.
const SECOND_OPERATOR: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

/// A deploy credential asked for: its project, the operator asking, and the body's type and text.
struct Asked<'a> {
    project: &'a str,
    operator: &'a str,
    content_type: Option<&'a str>,
    body: Option<String>,
}

/// The operation API's answer to `asked`.
async fn issued(platform: &Platformed, asked: Asked<'_>) -> Answer {
    let call = Call {
        content_type: asked.content_type,
        body: asked.body,
        ..Call::new("POST", CREDENTIALS, &[asked.project]).with_token(asked.operator)
    };
    platform.send_to(&platform.router, OPERATION, call).await
}

/// A deploy credential of the platform's project asked for by its operator with `body` as JSON.
async fn issued_with(platform: &Platformed, body: &Value) -> Answer {
    let asked = Asked {
        project: &platform.project,
        operator: &platform.operator,
        content_type: Some("application/json"),
        body: Some(body.to_string()),
    };
    issued(platform, asked).await
}

/// What asking for a deploy credential for `subject` of `issuer` carries.
fn for_person(issuer: &str, subject: &str) -> Value {
    json!({"person": {"issuer": issuer, "subject": subject}})
}

/// The upload of a bundle to `project` with `credential`: its status.
async fn uploaded(platform: &Platformed, project: &str, credential: &str) -> u16 {
    let call = Call::new("POST", UPLOAD, &[project])
        .json(&json!({"bundle": "export {};"}))
        .with_token(credential);
    platform
        .send_to(&platform.router, DEPLOY, call)
        .await
        .status
}

/// The ids of the people `project` knows by `subject`.
async fn people(platform: &Platformed, project: &str, subject: &str) -> Vec<String> {
    sqlx::query_scalar("SELECT id::text FROM person WHERE project_id = $1::uuid AND subject = $2")
        .bind(project)
        .bind(subject)
        .fetch_all(&platform.database.admin)
        .await
        .unwrap()
}

/// Each entry of `kind` in `project`, in order: the person and the operator it names.
async fn named(platform: &Platformed, project: &str, kind: &str) -> Vec<(Option<String>, bool)> {
    sqlx::query_as(
        "SELECT person_id::text, operator_id IS NOT NULL FROM record_entry
         WHERE project_id = $1::uuid AND kind = $2 ORDER BY seq",
    )
    .bind(project)
    .bind(kind)
    .fetch_all(&platform.database.admin)
    .await
    .unwrap()
}

/// The person the deploy credential `secret` names, and the person each version kept with that
/// credential names.
async fn kept_with(platform: &Platformed, secret: &str) -> (Option<String>, Vec<Option<String>>) {
    let person: Option<String> = sqlx::query_scalar(
        "SELECT person_id::text FROM deploy_credential
         WHERE secret_hash = sha256(convert_to($1, 'UTF8'))",
    )
    .bind(secret)
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    let versions = sqlx::query_scalar(
        "SELECT v.deployed_by::text FROM version v
         JOIN deploy_credential c ON (c.project_id, c.id) = (v.project_id, v.deploy_credential_id)
         WHERE c.secret_hash = sha256(convert_to($1, 'UTF8')) ORDER BY v.number",
    )
    .bind(secret)
    .fetch_all(&platform.database.admin)
    .await
    .unwrap();
    (person, versions)
}

#[tokio::test]
async fn a_deploy_credential_names_the_person_the_operator_states_and_each_version_deployed_with_it_names_them_in_postgres()
 {
    let (platform, _) = teamed().await;
    let manifest = notes(NOTES, "Adds a note.");
    let person = for_person(TEAM_ISSUER, MEMBER);
    let (version, credential) = platform.deploy_with(&manifest, Some(&person)).await;
    let found = people(&platform, &platform.project, MEMBER).await;
    assert_eq!(found.len(), 1);
    let deployer = found[0].clone();
    assert_eq!(version["deployed_by"], deployer.as_str());
    assert_eq!(
        kept_with(&platform, &credential).await,
        (Some(deployer.clone()), vec![Some(deployer.clone())])
    );
    // The same person signs in as a project admin at the team issuer, and is found, not added.
    platform.team_token(MEMBER).await;
    assert_eq!(
        people(&platform, &platform.project, MEMBER).await,
        std::slice::from_ref(&deployer)
    );
    let (unnamed, ci) = platform.deploy_with(&manifest, None).await;
    assert_eq!(unnamed["deployed_by"], Value::Null);
    assert_eq!(kept_with(&platform, &ci).await, (None, vec![None]));
    let project = &platform.project;
    assert_eq!(
        named(&platform, project, "deploy_credential.issued").await,
        [(Some(deployer.clone()), true), (None, true)]
    );
    assert_eq!(
        named(&platform, project, "version.deployed").await,
        [(Some(deployer), false), (None, false)]
    );
}

#[tokio::test]
async fn a_deploy_credential_asked_with_no_body_an_empty_one_or_null_names_no_one_in_postgres() {
    let (platform, _) = teamed().await;
    let project = platform.project.clone();
    let bodies = [
        (None, None),
        (Some("application/json"), Some(String::new())),
        (Some("application/json"), Some("null".to_owned())),
        (Some("application/json"), Some("{}".to_owned())),
        (Some("text/plain"), Some(String::new())),
    ];
    for (content_type, body) in bodies {
        let asked = Asked {
            project: &project,
            operator: &platform.operator,
            content_type,
            body,
        };
        assert_eq!(issued(&platform, asked).await.status, 201);
    }
    let unnamed = named(&platform, &project, "deploy_credential.issued").await;
    assert_eq!(unnamed, vec![(None, true); 5]);
}

#[tokio::test]
async fn a_deploy_credential_naming_a_person_of_an_issuer_the_project_does_not_trust_is_refused_and_leaves_nothing_in_postgres()
 {
    let (platform, invited) = teamed().await;
    let refusals = [
        (for_person("https://evil.example", MEMBER), 422),
        // The team project trusts no provider of its own: the invitation project's is not its.
        (for_person(ISSUER, MEMBER), 422),
        (for_person(&format!("{TEAM_ISSUER}/"), MEMBER), 422),
        (for_person(TEAM_ISSUER, ""), 400),
        (for_person(TEAM_ISSUER, "line\nbreak"), 400),
        (for_person(TEAM_ISSUER, &"s".repeat(256)), 400),
        (json!({"person": {"issuer": TEAM_ISSUER}}), 400),
        (json!({"person": null, "operator": "someone"}), 400),
    ];
    for (body, status) in refusals {
        let answer = issued_with(&platform, &body).await;
        assert_eq!(answer.status, status, "{body}");
    }
    let typed = Asked {
        project: &platform.project,
        operator: &platform.operator,
        content_type: Some("text/plain"),
        body: Some(for_person(TEAM_ISSUER, MEMBER).to_string()),
    };
    assert_eq!(issued(&platform, typed).await.status, 415);
    let project = platform.project.clone();
    assert_eq!(people(&platform, &project, MEMBER).await.len(), 0);
    assert_eq!(
        named(&platform, &project, "deploy_credential.issued").await,
        []
    );
    // An invitation project's own providers name its deployers; the team issuer does not.
    let at = |body: Value| Asked {
        project: &invited,
        operator: &platform.operator,
        content_type: Some("application/json"),
        body: Some(body.to_string()),
    };
    let team = issued(&platform, at(for_person(TEAM_ISSUER, MEMBER))).await;
    assert_eq!(team.status, 422);
    let own = issued(&platform, at(for_person(ISSUER, MEMBER))).await;
    assert_eq!(own.status, 201);
    assert_eq!(people(&platform, &invited, MEMBER).await.len(), 1);
}

#[tokio::test]
async fn an_operator_obtaining_a_deploy_credential_for_a_project_it_does_not_run_or_deploying_with_one_after_it_expired_is_refused_in_postgres()
 {
    let (platform, invited) = teamed().await;
    sqlx::query(
        "INSERT INTO operator_credential (secret_hash) VALUES (sha256(convert_to($1, 'UTF8')))",
    )
    .bind(SECOND_OPERATOR)
    .execute(&platform.database.admin)
    .await
    .unwrap();
    let project = platform.project.clone();
    for body in [None, Some(for_person(TEAM_ISSUER, MEMBER).to_string())] {
        let asked = Asked {
            project: &project,
            operator: SECOND_OPERATOR,
            content_type: body.as_ref().map(|_| "application/json"),
            body,
        };
        assert_eq!(issued(&platform, asked).await.status, 404);
    }
    assert_eq!(people(&platform, &project, MEMBER).await.len(), 0);
    assert_eq!(
        named(&platform, &project, "deploy_credential.issued").await,
        []
    );
    let credential = issued_with(&platform, &json!({})).await.json()["credential"]
        .as_str()
        .unwrap()
        .to_owned();
    // A project's credential deploys no other project.
    assert_eq!(uploaded(&platform, &invited, &credential).await, 401);
    assert_eq!(uploaded(&platform, &project, &credential).await, 202);
    sqlx::query(
        "UPDATE deploy_credential SET expires_at = now() - interval '1 second'
         WHERE secret_hash = sha256(convert_to($1, 'UTF8'))",
    )
    .bind(&credential)
    .execute(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(uploaded(&platform, &project, &credential).await, 401);
    let read = platform.read_version(&credential, "1").await;
    assert_eq!(read.status, 401);
    let versions: i64 =
        sqlx::query_scalar("SELECT count(*) FROM version WHERE project_id = $1::uuid")
            .bind(&project)
            .fetch_one(&platform.database.admin)
            .await
            .unwrap();
    assert_eq!(versions, 1);
}
