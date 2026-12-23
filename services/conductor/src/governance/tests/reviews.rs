//! The review setting, through the governance and deploy APIs as `conductor serve` serves them, on
//! a team project whose admins sign in at the team issuer: read by a project admin, set only as an
//! act after a fresh sign-in, and recorded with its person; while it is on, the person who deployed
//! a version never approves its changes, and those of a version whose deploy named no one pass only
//! with two different project admins. Each refusal is recorded with its person. Each attack the
//! security zones name has its own test, named as the attack.

use serde_json::{Value, json};

use crate::identity::tests::clients::{CLI, VERIFIER};
use crate::identity::tests::governed::{ACTS, CHANGES, PERFORM, notes};
use crate::identity::tests::team::{MEMBER, teamed};
use crate::identity::tests::{Answer, Call, Platformed, query_value};
use crate::platform::testing::TEAM_ISSUER;

const REVIEW: &str = "/v1/projects/{project_id}/review";
const GOVERNOR: &str = "/v1/projects/{project_id}/governance";
/// The project's second admin, whom the team issuer's claim names too.
const SECOND: &str = "team-member-2";
const DESCRIPTION: &str = "Adds a note.";

/// A team project with two project admins, each with a governance token of `CLI`.
struct Reviewed {
    platform: Platformed,
    first: String,
    second: String,
}

/// A team project whose admins `MEMBER` and `SECOND` each hold a governance token.
async fn reviewed() -> Reviewed {
    let (platform, _) = teamed().await;
    let first = platform.team_token(MEMBER).await;
    let second = platform.team_token(SECOND).await;
    assert_eq!(platform.admins().await, 2);
    Reviewed {
        platform,
        first,
        second,
    }
}

/// What asking for a deploy credential for `subject` of the team issuer carries.
fn for_person(subject: &str) -> Value {
    json!({"person": {"issuer": TEAM_ISSUER, "subject": subject}})
}

impl Platformed {
    /// Asks for the act `body` names with `token`; the answer.
    async fn ask_as(&self, token: &str, body: &Value) -> Answer {
        let call = Call::new("POST", ACTS, &[&self.project])
            .json(body)
            .with_token(token);
        self.send(call).await
    }

    /// Performs `act` with `token` and `payload`; the answer.
    async fn perform_with(&self, token: &str, act: &str, payload: &Value) -> Answer {
        let call = Call::new("POST", PERFORM, &[&self.project, act])
            .json(payload)
            .with_token(token);
        self.send(call).await
    }

    /// Asks for the act `body` names with `subject`'s `token`, signs them in again for it at the
    /// team issuer, and performs it with that sign-in's code: the answer that refused asking, or
    /// performing's.
    async fn team_act(&self, (token, subject): (&str, &str), body: &Value) -> Answer {
        let asked = self.ask_as(token, body).await;
        if asked.status != 201 {
            return asked;
        }
        let act = asked.json()["id"].as_str().unwrap().to_owned();
        let started = self.client_start(CLI, &[("act", &act)]).await;
        let back = self
            .team_returned(started, subject, |claims| self.key.sign(&claims))
            .await;
        let code = query_value(back.location(), "code").unwrap();
        let payload = json!({"code": code, "code_verifier": VERIFIER});
        self.perform_with(token, &act, &payload).await
    }

    /// Turns the review setting on or off as `subject`, with a fresh sign-in.
    async fn set_review(&self, (token, subject): (&str, &str), required: bool) -> Answer {
        let body = json!({"kind": "set_review", "required": required});
        self.team_act((token, subject), &body).await
    }

    /// The review setting as `token` reads it.
    async fn review(&self, token: &str) -> Answer {
        let call = Call::new("GET", REVIEW, &[&self.project]).with_token(token);
        self.send(call).await
    }

    /// The changes that wait, as `token` reads them.
    async fn waits(&self, token: &str) -> Value {
        let call = Call::new("GET", CHANGES, &[&self.project]).with_token(token);
        let answer = self.send(call).await;
        assert_eq!(answer.status, 200);
        answer.json()
    }

    /// Approves the changes that wait as `subject`, with a fresh sign-in.
    async fn approve_as(&self, (token, subject): (&str, &str)) -> Answer {
        let waiting = self.waits(token).await;
        let body = json!({
            "kind": "approve_changes",
            "version_id": waiting["version_id"],
            "manifest_hash": waiting["manifest_hash"]
        });
        self.team_act((token, subject), &body).await
    }

    /// The id of the person the team issuer vouches for as `subject`.
    async fn team_person(&self, subject: &str) -> String {
        self.person_of(TEAM_ISSUER, subject).await.unwrap()
    }

    /// Each entry of `kind`, in order: the person it names, its version and its outcome.
    async fn in_record(&self, kind: &str) -> Vec<(Option<String>, Option<String>, Option<String>)> {
        sqlx::query_as(
            "SELECT person_id::text, version_id::text, outcome FROM record_entry
             WHERE project_id = $1::uuid AND kind = $2 ORDER BY seq",
        )
        .bind(&self.project)
        .bind(kind)
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }

    /// How many Grants the project keeps.
    async fn granted(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM tool_grant WHERE project_id = $1::uuid")
            .bind(&self.project)
            .fetch_one(&self.database.admin)
            .await
            .unwrap()
    }
}

/// The review a version is answered with: whether it is required, its approvals and how many more
/// it needs.
fn review_of(version: &Value) -> (bool, u64, u64) {
    let review = &version["review"];
    (
        review["required"].as_bool().unwrap(),
        review["approvals"].as_u64().unwrap(),
        review["needed"].as_u64().unwrap(),
    )
}

/// That `answer` refused with `status`, naming `code`.
fn refused(answer: &Answer, status: u16, code: &str) {
    assert_eq!(
        answer.status,
        status,
        "{}",
        String::from_utf8_lossy(&answer.body)
    );
    assert_eq!(answer.json()["error"], code);
}

#[tokio::test]
async fn the_review_setting_is_read_through_the_governance_api_off_until_a_project_admin_sets_it_in_postgres()
 {
    let reviewed = reviewed().await;
    let platform = &reviewed.platform;
    let unset = platform.review(&reviewed.first).await;
    assert_eq!(unset.status, 200);
    assert_eq!(
        unset.json(),
        json!({"required": false, "set_by": null, "set_at": null})
    );
    let on = platform.set_review((&reviewed.first, MEMBER), true).await;
    assert_eq!(on.status, 200, "{}", String::from_utf8_lossy(&on.body));
    assert_eq!(on.json()["kind"], "set_review");
    let set = platform.review(&reviewed.second).await.json();
    assert_eq!(set["required"], true);
    assert_eq!(set["set_by"], platform.team_person(MEMBER).await.as_str());
    assert!(set["set_at"].as_str().unwrap().ends_with('Z'));
    let call = Call::new("GET", REVIEW, &[&platform.project]);
    assert_eq!(platform.send(call).await.status, 401);
}

#[tokio::test]
async fn with_the_review_setting_on_a_deploys_changes_wait_for_a_project_admin_other_than_its_deployer_in_postgres()
 {
    let reviewed = reviewed().await;
    let platform = &reviewed.platform;
    platform.set_review((&reviewed.first, MEMBER), true).await;
    let deployer = platform.team_person(MEMBER).await;
    let manifest = notes("api.notes.example", DESCRIPTION);
    let (version, _) = platform
        .deploy_with(&manifest, Some(&for_person(MEMBER)))
        .await;
    assert_eq!(version["deployed_by"], deployer.as_str());
    assert_eq!(review_of(&version), (true, 0, 1));
    let waiting = platform.waits(&reviewed.second).await;
    assert_eq!(waiting["changes"].as_array().unwrap().len(), 3);
    let approved = platform.approve_as((&reviewed.second, SECOND)).await;
    assert_eq!(approved.status, 200);
    assert_eq!(approved.json()["needed"], 0);
    assert_eq!(platform.waits(&reviewed.second).await["changes"], json!([]));
    let version_id = waiting["version_id"].as_str().map(str::to_owned);
    let second = Some(platform.team_person(SECOND).await);
    assert_eq!(
        platform.in_record("changes.approved").await,
        [(second, version_id.clone(), None)]
    );
    assert_eq!(
        platform.in_record("version.deployed").await,
        [(Some(deployer), version_id, None)]
    );
}

#[tokio::test]
async fn with_the_review_setting_on_the_person_who_deployed_a_version_approving_its_changes_alone_is_refused_and_recorded_in_postgres()
 {
    let reviewed = reviewed().await;
    let platform = &reviewed.platform;
    platform.set_review((&reviewed.first, MEMBER), true).await;
    let manifest = notes("api.notes.example", DESCRIPTION);
    platform
        .deploy_with(&manifest, Some(&for_person(MEMBER)))
        .await;
    let waiting = platform.waits(&reviewed.first).await;
    for _ in 0..2 {
        let alone = platform.approve_as((&reviewed.first, MEMBER)).await;
        refused(&alone, 403, "review.deployer");
    }
    assert_eq!(platform.granted().await, 0);
    assert_eq!(platform.waits(&reviewed.first).await, waiting);
    let refusal = (
        Some(platform.team_person(MEMBER).await),
        waiting["version_id"].as_str().map(str::to_owned),
        Some("review.deployer".to_owned()),
    );
    assert_eq!(
        platform.in_record("changes.refused").await,
        [refusal.clone(), refusal]
    );
    assert_eq!(platform.in_record("changes.approved").await, []);
}

#[tokio::test]
async fn a_project_admin_turning_the_review_setting_off_without_a_fresh_sign_in_is_refused_and_each_change_is_recorded_with_its_person_in_postgres()
 {
    let reviewed = reviewed().await;
    let platform = &reviewed.platform;
    let on = platform.set_review((&reviewed.first, MEMBER), true).await;
    assert_eq!(on.status, 200);
    let off = json!({"kind": "set_review", "required": false});
    let asked = platform.ask_as(&reviewed.second, &off).await;
    assert_eq!(asked.status, 201);
    let act = asked.json()["id"].as_str().unwrap().to_owned();
    let alone = platform
        .perform_with(&reviewed.second, &act, &json!({}))
        .await;
    assert_eq!(alone.status, 403);
    let code = platform.team_code(SECOND, |_| {}).await.unwrap();
    let signed_in = json!({"code": code, "code_verifier": VERIFIER});
    let with_sign_in_code = platform
        .perform_with(&reviewed.second, &act, &signed_in)
        .await;
    assert_eq!(with_sign_in_code.status, 403);
    assert_eq!(
        platform.review(&reviewed.second).await.json()["required"],
        true
    );
    let turned_off = platform.set_review((&reviewed.second, SECOND), false).await;
    assert_eq!(turned_off.status, 200);
    assert_eq!(
        platform.review(&reviewed.first).await.json()["required"],
        false
    );
    let (first, second) = (
        platform.team_person(MEMBER).await,
        platform.team_person(SECOND).await,
    );
    assert_eq!(
        platform.in_record("review.changed").await,
        [
            (Some(first), None, Some("on".to_owned())),
            (Some(second), None, Some("off".to_owned()))
        ]
    );
    // Off, the person who deployed a version approves its changes alone, as before.
    let manifest = notes("api.notes.example", DESCRIPTION);
    platform
        .deploy_with(&manifest, Some(&for_person(MEMBER)))
        .await;
    let approved = platform.approve_as((&reviewed.first, MEMBER)).await;
    assert_eq!(approved.status, 200);
    assert_eq!(platform.granted().await, 1);
}

#[tokio::test]
async fn turning_the_review_setting_on_with_fewer_than_two_project_admins_is_refused_and_recorded_in_postgres()
 {
    let (platform, _) = teamed().await;
    let token = platform.team_token(MEMBER).await;
    assert_eq!(platform.admins().await, 1);
    let on = platform.set_review((&token, MEMBER), true).await;
    refused(&on, 409, "review.too_few_admins");
    assert_eq!(platform.review(&token).await.json()["required"], false);
    assert_eq!(
        platform.in_record("review.refused").await,
        [(
            Some(platform.team_person(MEMBER).await),
            None,
            Some("review.too_few_admins".to_owned())
        )]
    );
    assert_eq!(platform.in_record("review.changed").await, []);
    let off = platform.set_review((&token, MEMBER), false).await;
    assert_eq!(off.status, 200);
}

#[tokio::test]
async fn with_the_review_setting_on_a_version_whose_deploy_names_no_person_approved_by_one_project_admin_alone_or_twice_by_the_same_waits_for_a_second_in_postgres()
 {
    let reviewed = reviewed().await;
    let platform = &reviewed.platform;
    platform.set_review((&reviewed.first, MEMBER), true).await;
    let manifest = notes("api.notes.example", DESCRIPTION);
    let (version, credential) = platform.deploy_with(&manifest, None).await;
    assert_eq!(version["deployed_by"], Value::Null);
    assert_eq!(review_of(&version), (true, 0, 2));
    let waiting = platform.waits(&reviewed.first).await;
    let first = platform.approve_as((&reviewed.first, MEMBER)).await;
    assert_eq!(first.status, 200);
    assert_eq!(first.json()["needed"], 1);
    assert_eq!(platform.granted().await, 0);
    assert_eq!(platform.waits(&reviewed.first).await, waiting);
    let number = version["version"].to_string();
    let read = platform.read_version(&credential, &number).await.json();
    assert_eq!(review_of(&read), (true, 1, 1));
    let twice = platform.approve_as((&reviewed.first, MEMBER)).await;
    refused(&twice, 409, "review.same_person");
    assert_eq!(platform.granted().await, 0);
    let version_id = waiting["version_id"].as_str().map(str::to_owned);
    let (by_first, by_second) = (
        Some(platform.team_person(MEMBER).await),
        Some(platform.team_person(SECOND).await),
    );
    assert_eq!(
        platform.in_record("changes.reviewed").await,
        [(by_first.clone(), version_id.clone(), None)]
    );
    let same = Some("review.same_person".to_owned());
    assert_eq!(
        platform.in_record("changes.refused").await,
        [(by_first, version_id.clone(), same)]
    );
    let second = platform.approve_as((&reviewed.second, SECOND)).await;
    assert_eq!(second.status, 200);
    assert_eq!(second.json()["needed"], 0);
    assert_eq!(platform.granted().await, 1);
    assert_eq!(
        platform.in_record("changes.approved").await,
        [(by_second, version_id, None)]
    );
    let read = platform.read_version(&credential, &number).await.json();
    assert_eq!(review_of(&read), (true, 1, 0));
}

#[tokio::test]
async fn a_deploy_credential_never_approves_nor_reads_through_the_governance_api_in_postgres() {
    let reviewed = reviewed().await;
    let platform = &reviewed.platform;
    let manifest = notes("api.notes.example", DESCRIPTION);
    let (_, credential) = platform.deploy_with(&manifest, None).await;
    let waiting = platform.waits(&reviewed.first).await;
    let approving = json!({
        "kind": "approve_changes",
        "version_id": waiting["version_id"],
        "manifest_hash": waiting["manifest_hash"]
    });
    assert_eq!(platform.ask_as(&credential, &approving).await.status, 401);
    let setting = json!({"kind": "set_review", "required": false});
    assert_eq!(platform.ask_as(&credential, &setting).await.status, 401);
    for path in [REVIEW, GOVERNOR, CHANGES] {
        let call = Call::new("GET", path, &[&platform.project]).with_token(&credential);
        assert_eq!(platform.send(call).await.status, 401, "{path}");
    }
    assert_eq!(platform.granted().await, 0);
}

#[tokio::test]
async fn a_newer_version_makes_an_earlier_review_worthless_in_postgres() {
    let reviewed = reviewed().await;
    let platform = &reviewed.platform;
    platform.set_review((&reviewed.first, MEMBER), true).await;
    platform
        .deploy_with(&notes("api.notes.example", DESCRIPTION), None)
        .await;
    let earlier = platform.waits(&reviewed.first).await;
    let first = platform.approve_as((&reviewed.first, MEMBER)).await;
    assert_eq!(first.json()["needed"], 1);
    let (newer, _) = platform
        .deploy_with(&notes("api2.notes.example", DESCRIPTION), None)
        .await;
    assert_eq!(review_of(&newer), (true, 0, 2));
    let outdated = json!({
        "kind": "approve_changes",
        "version_id": earlier["version_id"],
        "manifest_hash": earlier["manifest_hash"]
    });
    let late = platform
        .team_act((&reviewed.second, SECOND), &outdated)
        .await;
    assert_eq!(late.status, 409);
    let reviewing = platform.approve_as((&reviewed.second, SECOND)).await;
    assert_eq!(reviewing.json()["needed"], 1);
    assert_eq!(platform.granted().await, 0);
    let passing = platform.approve_as((&reviewed.first, MEMBER)).await;
    assert_eq!(passing.json()["needed"], 0);
    assert_eq!(platform.granted().await, 1);
}
