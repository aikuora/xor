//! `record_call` against conductor's own migrations in PostgreSQL 18, as the application role, and
//! model calls with their outcomes and usage in `model_calls`. Each test's name ends in
//! `in_postgres`, so `moon run repo:integration` runs them apart.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::database::testing::{
    Database, PROJECT, allowed, database, run, step, until, until_one_waits,
};
use crate::database::{Hold, StoreError, Work};
use crate::governance::{Called, Endpoint, Method, Standing, ToolName};
use crate::identity::tests::governed::{ADMIN, REVOCATION, governed};
use crate::identity::tests::{Answer, Platformed};
use crate::ids::{ApprovalId, PersonId, ProjectId, RunId, StepId};
use crate::platform::{Platform, without_vault};

use crate::runs::Refusal;

use super::application::{Asked, RecordError, Sent, record_call};
use super::ports::Allowance;

mod chain;
mod model_calls;

const OTHER_PROJECT: &str = "7a1c3e5f-0000-4000-8000-000000000002";

fn notes(path: &str) -> Endpoint {
    Endpoint {
        connector: "notes".to_owned(),
        name: "create".to_owned(),
        method: Method::Post,
        path: path.to_owned(),
    }
}

/// The call of `sequence` to `endpoint` as the step `step`, with the body every test sends.
fn asked<'a>(step: &'a StepId, endpoint: &'a Endpoint, sequence: u32) -> Asked<'a> {
    Asked {
        step,
        endpoint,
        sequence,
        body: "{\"text\":\"hello\"}",
    }
}

async fn record_at(
    database: &Database,
    (run, step): (&RunId, &StepId),
    (endpoint, sequence): (&Endpoint, u32),
) -> Result<i64, RecordError> {
    let platform = without_vault(&database.app);
    let project = ProjectId::parse(PROJECT).unwrap();
    record_call(
        (
            &platform.record,
            &platform.runs,
            &platform,
            &platform.metering,
        ),
        &project,
        run,
        asked(step, endpoint, sequence),
    )
    .await
    .map(|sent| sent.entry)
}

/// Records `run`'s call to `endpoint` as its step, which is let out, at sequence 1; a run of
/// another project gets a step of no run.
async fn record(database: &Database, run: &RunId, endpoint: &Endpoint) -> Result<i64, RecordError> {
    let saved: Option<String> =
        sqlx::query_scalar("SELECT id::text FROM step WHERE run_id = $1::uuid AND sequence = 1")
            .bind(run.as_str())
            .fetch_optional(&database.admin)
            .await
            .unwrap();
    let step = StepId::parse(&saved.unwrap_or_else(|| OTHER_PROJECT.to_owned())).unwrap();
    record_at(database, (run, &step), (endpoint, 1)).await
}

async fn external_calls(database: &Database) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM record_entry WHERE kind = 'external_call'")
        .fetch_one(&database.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn records_the_running_runs_own_call_in_postgres() {
    let database = database().await;
    allowed(&database, PROJECT).await;
    let running = run(&database, PROJECT, "running").await;
    let sent = step(&database, (PROJECT, &running), "allowed").await;
    let entry = record(&database, &running, &notes("/notes")).await.unwrap();
    assert!(entry >= 1);
    let (body, named): (String, String) = sqlx::query_as(
        "SELECT c.body, e.step_id::text FROM record_entry e
         JOIN record_content c ON c.id = e.content_id
         WHERE e.id = $1 AND e.run_id::text = $2 AND e.path = '/notes'",
    )
    .bind(entry)
    .bind(running.as_str())
    .fetch_one(&database.admin)
    .await
    .unwrap();
    assert_eq!(
        (body.as_str(), named),
        ("{\"text\":\"hello\"}", sent.to_string())
    );
    let state: String = sqlx::query_scalar("SELECT state FROM step WHERE id = $1::uuid")
        .bind(sent.as_str())
        .fetch_one(&database.admin)
        .await
        .unwrap();
    assert_eq!(state, "sent");
}

/// External calls attack 7, over several calls of one run: before and after a call it recorded,
/// a run's call to an endpoint its Grant does not include is refused, as is any call of a run
/// that is not running or not the project's, and none is recorded.
#[tokio::test]
async fn refuses_any_other_call_in_postgres() {
    let database = database().await;
    allowed(&database, PROJECT).await;
    let running = run(&database, PROJECT, "running").await;
    let steps = step(&database, (PROJECT, &running), "allowed").await;
    let queued = run(&database, PROJECT, "queued").await;
    let finished = run(&database, PROJECT, "succeeded").await;
    let elsewhere = run(&database, OTHER_PROJECT, "running").await;
    let mut admin = notes("/admin");
    admin.name = "admin".to_owned();
    let refused = [
        (&running, notes("/notes/1"), Refusal::NotUsed),
        (&running, admin.clone(), Refusal::NotUsed),
        (&queued, notes("/notes"), Refusal::NotRunning),
        (&finished, notes("/notes"), Refusal::NotRunning),
        (&elsewhere, notes("/notes"), Refusal::NotRunning),
    ];
    for (run, endpoint, refusal) in &refused {
        let outcome = record(&database, run, endpoint).await;
        assert!(
            matches!(outcome, Err(RecordError::Refused(found)) if found == *refusal),
            "{run} {endpoint:?}: {outcome:?}"
        );
    }
    assert_eq!(external_calls(&database).await, 0);
    record(&database, &running, &notes("/notes")).await.unwrap();
    for endpoint in [notes("/notes/1"), admin] {
        let outcome = record_at(&database, (&running, &steps), (&endpoint, 2)).await;
        assert!(
            matches!(outcome, Err(RecordError::Refused(Refusal::NotUsed))),
            "{endpoint:?}: {outcome:?}"
        );
    }
    assert_eq!(external_calls(&database).await, 1);
}

#[tokio::test]
async fn refuses_a_call_without_a_grant_or_a_live_credential_in_postgres() {
    let database = database().await;
    let running = run(&database, PROJECT, "running").await;
    let outcome = record(&database, &running, &notes("/notes")).await;
    assert!(
        matches!(outcome, Err(RecordError::Refused(Refusal::NotUsed))),
        "{outcome:?}"
    );
    allowed(&database, PROJECT).await;
    sqlx::query("DELETE FROM connector_credential")
        .execute(&database.admin)
        .await
        .unwrap();
    let outcome = record(&database, &running, &notes("/notes")).await;
    assert!(
        matches!(
            outcome,
            Err(RecordError::Refused(Refusal::CredentialRevoked))
        ),
        "{outcome:?}"
    );
    let entries: i64 = sqlx::query_scalar("SELECT count(*) FROM record_entry")
        .fetch_one(&database.admin)
        .await
        .unwrap();
    assert_eq!(entries, 0);
}

/// Governance's and credentials' real answers on a call, read by `record_call` while it holds the
/// connector's calls, which then waits, once both are read, until `released`, before recording.
struct Paused<'a> {
    stores: &'a Platform,
    checked: &'a AtomicBool,
    released: &'a AtomicBool,
}

impl Allowance for Paused<'_> {
    async fn called(
        &self,
        work: &mut Work,
        tool: &ToolName,
        named: (&str, &str),
    ) -> Result<Option<Called>, StoreError> {
        self.stores.called(work, tool, named).await
    }

    async fn credential(&self, work: &mut Work, connector: &str) -> Result<Standing, StoreError> {
        let standing = self.stores.credential(work, connector).await?;
        self.checked.store(true, Ordering::SeqCst);
        until(|| self.released.load(Ordering::SeqCst)).await;
        Ok(standing)
    }

    async fn model_key(
        &self,
        work: &mut Work,
        provider: &protocol::ModelProvider,
    ) -> Result<Standing, StoreError> {
        self.stores.model_key(work, provider).await
    }

    async fn approved(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
    ) -> Result<Option<(PersonId, u32, String)>, StoreError> {
        self.stores.approved(work, approval).await
    }
}

/// Records `run`'s call while `revoking` revokes what allows it, once the call's Grant and
/// credential were read and before it is recorded: what recording answered, and the revocation.
async fn revoked_while_checked(
    platform: &Platformed,
    run: &str,
    revoking: impl Future<Output = Answer>,
) -> (Result<Sent, RecordError>, Answer) {
    let stores = without_vault(&platform.database.app);
    let (checked, released, revoked) = (
        AtomicBool::new(false),
        AtomicBool::new(false),
        AtomicBool::new(false),
    );
    let paused = Paused {
        stores: &stores,
        checked: &checked,
        released: &released,
    };
    let project = ProjectId::parse(&platform.project).unwrap();
    let step = StepId::parse(&platform.step_id(run, 1).await.unwrap()).unwrap();
    let run = RunId::parse(run).unwrap();
    let endpoint = notes("/notes");
    let recording = record_call(
        (&stores.record, &stores.runs, &paused, &stores.metering),
        &project,
        &run,
        asked(&step, &endpoint, 1),
    );
    let checked = || checked.load(Ordering::SeqCst);
    let revoking = async {
        until(checked).await;
        let answer = revoking.await;
        revoked.store(true, Ordering::SeqCst);
        answer
    };
    let releasing = async {
        until(checked).await;
        until_one_waits(&platform.database, || revoked.load(Ordering::SeqCst)).await;
        released.store(true, Ordering::SeqCst);
    };
    let (recorded, answer, ()) = tokio::join!(recording, revoking, releasing);
    (recorded, answer)
}

/// Where the revocation `revocation` stands, as `session` reads it.
async fn standing(platform: &Platformed, session: &str, revocation: &str) -> String {
    let values = [platform.project.as_str(), revocation];
    let answer = platform.read(session, REVOCATION, &values).await;
    answer.json()["state"].as_str().unwrap().to_owned()
}

/// That `run`'s call was recorded before `revocation`, and is counted by it: the revocation
/// stays pending until the run ends.
async fn counted(
    platform: &Platformed,
    (session, run): (&str, &str),
    recorded: &Result<Sent, RecordError>,
    revocation: &str,
) {
    assert!(recorded.is_ok(), "{recorded:?}");
    assert_eq!(standing(platform, session, revocation).await, "pending");
    assert_eq!(platform.finish(run, "succeeded").await.status, 204);
    assert_eq!(standing(platform, session, revocation).await, "confirmed");
}

#[tokio::test]
async fn a_call_checked_while_its_grant_is_revoked_is_counted_by_the_revocation_in_postgres() {
    let (platform, session) = governed().await;
    let running = platform.running_run().await;
    let grant = platform.grants(&session).await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let revoking = platform.revoke_grant(&session, &grant);
    let (recorded, revoked) = revoked_while_checked(&platform, &running, revoking).await;
    assert_eq!(revoked.status, 200);
    counted(&platform, (&session, &running), &recorded, &grant).await;
}

#[tokio::test]
async fn a_call_checked_while_its_credential_is_revoked_is_counted_by_the_revocation_in_postgres() {
    let (platform, session) = governed().await;
    let running = platform.running_run().await;
    let revoking = platform.revoke_credential(&session, "notes");
    let (recorded, revoked) = revoked_while_checked(&platform, &running, revoking).await;
    let revocation = revoked.json()["revocation_id"].as_str().unwrap().to_owned();
    counted(&platform, (&session, &running), &recorded, &revocation).await;
}

#[tokio::test]
async fn a_call_asked_while_its_grant_is_being_revoked_is_refused_in_postgres() {
    let (platform, session) = governed().await;
    let running = platform.running_run().await;
    let grant = platform.grants(&session).await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let person = platform.person_id(ADMIN).await;
    let project = ProjectId::parse(&platform.project).unwrap();
    // A revocation under way: the connector's calls held alone and the Grant marked revoked, not
    // committed yet.
    let mut revoking = Work::begin(&platform.database.app, &project).await.unwrap();
    revoking.hold(&project, "notes", Hold::Alone).await.unwrap();
    sqlx::query(
        "UPDATE tool_grant SET revoked_at = now(), revoked_by = $2::uuid WHERE id = $1::uuid",
    )
    .bind(&grant)
    .bind(&person)
    .execute(revoking.connection())
    .await
    .unwrap();
    let stores = without_vault(&platform.database.app);
    let step = StepId::parse(&platform.step_id(&running, 1).await.unwrap()).unwrap();
    let run = RunId::parse(&running).unwrap();
    let endpoint = notes("/notes");
    let finished = AtomicBool::new(false);
    let recording = async {
        let recorded = record_call(
            (&stores.record, &stores.runs, &stores, &stores.metering),
            &project,
            &run,
            asked(&step, &endpoint, 1),
        )
        .await;
        finished.store(true, Ordering::SeqCst);
        recorded
    };
    let committing = async {
        until_one_waits(&platform.database, || finished.load(Ordering::SeqCst)).await;
        revoking.commit().await.unwrap();
    };
    let (recorded, ()) = tokio::join!(recording, committing);
    assert!(
        matches!(recorded, Err(RecordError::Revoked)),
        "{recorded:?}"
    );
    assert_eq!(platform.entries("external_call").await.len(), 0);
    assert_eq!(platform.entries("call.refused").await.len(), 1);
}

#[tokio::test]
async fn a_runs_call_of_a_sequence_already_recorded_is_refused_in_postgres() {
    let (platform, _) = governed().await;
    let running = platform.running_run().await;
    assert_eq!(platform.record(&running).await.status, 201);
    assert_eq!(platform.record(&running).await.status, 409);
    let sequences: Vec<Option<i32>> = sqlx::query_scalar(
        "SELECT sequence FROM record_entry WHERE kind = 'external_call' AND run_id = $1::uuid",
    )
    .bind(&running)
    .fetch_all(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(sequences, [Some(1)]);
}
