//! Team projects, made through the operation API: only on an engine with a team issuer, trusting no
//! provider of their own unless they list one, and with no invitation, since the team issuer's role
//! claim names their admins.

use schema::Served;
use serde_json::{Value, json};

use crate::database::testing::{Database, database};
use crate::platform::testing::team;
use crate::platform::{self, Platform};
use crate::platform_api;

use super::super::{PgTenancy, install};
use super::{CREATE, new_project};

/// The operator's credential, and the operation API of an engine whose team issuer is `team`.
async fn operation(
    database: &Database,
    team: Option<crate::tenancy::Provider>,
) -> (String, Served) {
    let operator = install(&PgTenancy::new(database.app.clone()))
        .await
        .unwrap()
        .unwrap();
    let mut served: Platform = platform::without_vault(&database.app);
    served.tenancy = served.tenancy.with_team(team);
    (operator, Served::start(platform_api(served)).await.unwrap())
}

/// What the superuser sees of the projects named `name`: whether each is a team project, and how
/// many invitations and trusted providers it has.
async fn made(database: &Database, name: &str) -> Vec<(bool, i64, i64)> {
    sqlx::query_as(
        "SELECT p.team,
                (SELECT count(*) FROM invitation i WHERE i.project_id = p.project_id),
                (SELECT count(*) FROM trusted_provider t WHERE t.project_id = p.project_id)
         FROM project p WHERE p.name = $1",
    )
    .bind(name)
    .fetch_all(&database.admin)
    .await
    .unwrap()
}

#[tokio::test]
async fn a_team_project_is_refused_on_an_engine_without_a_team_issuer_in_postgres() {
    let database = database().await;
    let (operator, api) = operation(&database, None).await;
    let asked = json!({"name": "acme-team", "team": true});
    let refused = api
        .call_as(&CREATE, &[], Some(&operator), Some(&asked))
        .await
        .unwrap();
    assert_eq!(refused.status, 422);
    let reason = String::from_utf8_lossy(&refused.body);
    assert!(reason.contains("no team issuer"), "{reason}");
    assert_eq!(made(&database, "acme-team").await.len(), 0);
    // An invitation project is made as before, and is no team project.
    let invited = api
        .call_as(&CREATE, &[], Some(&operator), Some(&new_project("acme")))
        .await
        .unwrap();
    assert_eq!(invited.status, 201);
    assert_eq!(made(&database, "acme").await, [(false, 1, 1)]);
}

#[tokio::test]
async fn a_team_project_needs_no_provider_and_writes_no_invitation_in_postgres() {
    let database = database().await;
    let (operator, api) = operation(&database, Some(team())).await;
    let call = |body: Value| {
        let api = &api;
        let operator = operator.clone();
        async move {
            api.call_as(&CREATE, &[], Some(&operator), Some(&body))
                .await
                .unwrap()
        }
    };
    let alone = call(json!({"name": "alone", "team": true})).await;
    assert_eq!(alone.status, 201);
    let answered: Value = alone.json().unwrap();
    assert!(answered.get("invitation").is_none(), "{answered}");
    assert_eq!(made(&database, "alone").await, [(true, 0, 0)]);
    // A team project may still trust providers for its apps' end users.
    let with_apps = json!({"name": "apps", "team": true, "oidc": [
        {"issuer": "https://accounts.acme.example", "client_id": "xor-acme"}
    ]});
    assert_eq!(call(with_apps).await.status, 201);
    assert_eq!(made(&database, "apps").await, [(true, 0, 1)]);
    // An invitation project still trusts at least one, and none trusts more than eight.
    assert_eq!(call(json!({"name": "bare"})).await.status, 400);
    let many: Vec<Value> = (0..9)
        .map(|n| json!({"issuer": format!("https://a{n}.acme.example"), "client_id": "x"}))
        .collect();
    let crowded = json!({"name": "crowded", "team": true, "oidc": many});
    assert_eq!(call(crowded).await.status, 400);
    assert_eq!(
        call(json!({"name": "invited", "team": false})).await.status,
        400
    );
    assert_eq!(made(&database, "bare").await.len(), 0);
}
