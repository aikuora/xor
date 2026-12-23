//! Each project's chain of entries: numbered from its head in the order they commit, with no gap,
//! whoever writes them and however many write at once, the feed's writer told of the project at
//! each commit, and the entries recorded before numbering left as they were.

use std::time::Duration;

use serde_json::json;
use sqlx::postgres::PgListener;

use crate::database::Work;
use crate::database::testing::{Database, PROJECT, database, database_before};
use crate::identity::tests::exchange::END_USER;
use crate::identity::tests::governed::governed;
use crate::identity::tests::modelled::{CLAUDE, SESSION, agents, answered, call, modelled};
use crate::identity::tests::{ISSUER, Platformed, project};
use crate::ids::{OperatorId, ProjectId};
use crate::record::testing::FakeTurns;

use super::super::adapters::postgres::PgRecord;
use super::super::application::{Change, record_change};
use super::super::domain::EntryKind;

/// How many times each kind of writer writes while the others do.
const ROUNDS: usize = 3;
/// The kinds the writers below write at once, each in its own kind of transaction.
const WRITTEN: [&str; 17] = [
    "run.started",
    "approval.pending",
    "run.waiting",
    "approval.approved",
    "approval.rejected",
    "external_call",
    "external_call.answered",
    "run.finished",
    "model_call",
    "model_call.answered",
    "deploy_credential.issued",
    "version.deployed",
    "version.built",
    "credential.entered",
    "sign_in.refused",
    "approval.refused",
    "tool_call.refused",
];
/// A well-formed approval id that names no approval.
const NOTHING: &str = "7a1c3e5f-0000-4000-8000-0000000000ff";
const OPERATOR: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
const OTHER_PROJECT: &str = "7a1c3e5f-0000-4000-8000-000000000002";

/// Checks that each project's entries are numbered 1 up to their count, each number once, the
/// last one its head's: how many projects have entries.
async fn numbered(database: &Database) -> usize {
    let chains: Vec<(String, Vec<Option<i64>>, Option<i64>)> = sqlx::query_as(
        "SELECT e.project_id::text, array_agg(e.seq ORDER BY e.seq), h.seq FROM record_entry e
         LEFT JOIN chain_head h ON h.project_id = e.project_id GROUP BY e.project_id, h.seq",
    )
    .fetch_all(&database.admin)
    .await
    .unwrap();
    for (project, seqs, head) in &chains {
        let count = i64::try_from(seqs.len()).unwrap();
        let expected: Vec<Option<i64>> = (1..=count).map(Some).collect();
        assert_eq!(seqs, &expected, "the entries of {project}");
        assert_eq!(*head, Some(count), "the head of {project}");
    }
    chains.len()
}

/// Records, as the operator `OPERATOR`, that it made `project`, in a work that commits only when
/// `committed`.
async fn made(database: &Database, project: &str, committed: bool) {
    let store = PgRecord::new(database.app.clone());
    let project = ProjectId::parse(project).unwrap();
    let operator = OperatorId::parse(OPERATOR).unwrap();
    let mut work = Work::begin(&database.app, &project).await.unwrap();
    let change = Change {
        operator: Some(&operator),
        ..Change::default()
    };
    let created = (EntryKind::ProjectCreated, change);
    record_change(&store, &mut work, &project, created)
        .await
        .unwrap();
    if committed {
        work.commit().await.unwrap();
    }
}

#[tokio::test]
async fn entries_recorded_before_numbering_keep_no_seq_and_their_head_starts_after_them_in_postgres()
 {
    let (database, migrator) = database_before(27).await;
    for kind in ["invitation.redeemed", "app.added"] {
        sqlx::query("INSERT INTO record_entry (project_id, kind) VALUES ($1::uuid, $2)")
            .bind(PROJECT)
            .bind(kind)
            .execute(&database.admin)
            .await
            .unwrap();
    }
    let rows = "SELECT ctid::text, xmin::text FROM record_entry ORDER BY id";
    let kept = || sqlx::query_as::<_, (String, String)>(rows).fetch_all(&database.admin);
    let before = kept().await.unwrap();
    crate::migrate(&migrator).await.unwrap();
    assert_eq!(kept().await.unwrap(), before, "no entry is rewritten");
    let updated = sqlx::query("UPDATE record_entry SET kind = kind")
        .execute(&database.admin)
        .await;
    assert!(updated.is_err(), "the record still refuses every update");
    made(&database, PROJECT, true).await;
    made(&database, PROJECT, true).await;
    let seqs: Vec<Option<i64>> = sqlx::query_scalar("SELECT seq FROM record_entry ORDER BY id")
        .fetch_all(&database.admin)
        .await
        .unwrap();
    assert_eq!(seqs, [None, None, Some(1), Some(2)]);
}

#[tokio::test]
async fn each_append_tells_its_project_at_commit_and_one_rolled_back_tells_no_one_in_postgres() {
    let database = database().await;
    let mut listener = PgListener::connect_with(&database.app).await.unwrap();
    listener.listen("xor_record").await.unwrap();
    made(&database, OTHER_PROJECT, false).await;
    made(&database, PROJECT, true).await;
    let told = tokio::time::timeout(Duration::from_secs(5), listener.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(told.payload(), PROJECT);
    assert_eq!(numbered(&database).await, 1, "nothing rolled back is kept");
}

/// Action record attack 5: a retried or resumed step leaves exactly one entry, and every entry has
/// one `seq`, with no gap, even where a retry was refused as a repeat, which takes no number.
#[tokio::test]
async fn every_entry_has_one_seq_with_no_gap_even_when_a_step_is_retried_in_postgres() {
    let (platform, _) = governed().await;
    let run = platform.running_run().await;
    assert_eq!(platform.entries("run.started").await.len(), 1);
    let recorded = platform.record(&run).await;
    assert_eq!(recorded.status, 201);
    assert_eq!(platform.record(&run).await.status, 409);
    let entry = recorded.json()["entry_id"].clone();
    let answer = json!({"answered": {"status": 201, "body": "{\"id\":1}"}});
    assert_eq!(platform.report(&entry, &answer).await.status, 201);
    assert_eq!(platform.report(&entry, &answer).await.status, 409);
    assert_eq!(platform.finish(&run, "succeeded").await.status, 204);
    assert_eq!(platform.finish(&run, "succeeded").await.status, 409);
    for kind in ["external_call", "external_call.answered", "run.finished"] {
        assert_eq!(platform.entries(kind).await.len(), 1, "{kind}");
    }
    assert_eq!(numbered(&platform.database).await, 1);
}

impl Platformed {
    /// A run of `add_note` from its request to its end: approved, sent, answered and returned, or
    /// rejected.
    async fn ran(&self, approved: bool) {
        if approved {
            self.ran_to_its_end().await;
        } else {
            let (_, approval) = self.waiting_run().await;
            assert_eq!(self.reject_run(&approval).await.status, 200);
        }
    }

    /// A model call of `SESSION`'s model step of `round`, recorded and answered.
    async fn answered_model_call(&self, turns: &FakeTurns, round: usize) {
        let step = format!("t2/a{}/1", round + 1);
        turns.under_way(SESSION, &step, "assistant");
        let recorded = self
            .model_call(&call(&self.project, &step, "assistant", CLAUDE))
            .await;
        assert_eq!(recorded.status, 201);
        let entry = recorded.json()["entry_id"].as_i64().unwrap();
        let usage = json!({"input_tokens": 120, "output_tokens": 30});
        let answer = answered(&self.project, &usage);
        assert_eq!(self.outcome(entry, &answer).await.status, 201);
    }

    /// The project admin's act of `round`, entering `notes`' credential again, and a refused
    /// sign-in of someone else: the only writer that signs in, since the provider hands out its
    /// tokens in turn.
    async fn acted(&self, governing: &str, round: usize) {
        assert_eq!(self.enter(governing, "notes").await.status, 200);
        let stranger = format!("stranger-{round}");
        let refused = self.sign_in(ISSUER, &stranger, None).await;
        assert_eq!(refused.back("reason").as_deref(), Some("not-admin"));
    }

    /// An end user's read of an approval that is not there, and their call of a tool that is not.
    async fn refused(&self, token: &str) {
        assert_eq!(self.read_approval_as(token, NOTHING).await.status, 404);
        assert_eq!(self.tool_call_as(token, "no_such_tool").await.status, 404);
    }
}

#[tokio::test]
async fn every_kind_of_writer_at_once_leaves_no_deadlock_and_no_gap_in_postgres() {
    let (platform, governing, turns) = modelled().await;
    assert_eq!(platform.enter(&governing, "notes").await.status, 200);
    let token = platform.end_user(END_USER).await;
    let runs = async {
        for round in 0..ROUNDS {
            platform.ran(round % 2 == 0).await;
        }
    };
    let models = async {
        for round in 0..ROUNDS {
            platform.answered_model_call(&turns, round).await;
        }
    };
    let deploys = async {
        for _ in 0..ROUNDS {
            platform.deploy(&agents()).await;
        }
    };
    let acts = async {
        for round in 0..ROUNDS {
            platform.acted(&governing, round).await;
        }
    };
    let refusals = async {
        for _ in 0..ROUNDS {
            platform.refused(&token).await;
        }
    };
    let projects = async {
        for round in 0..ROUNDS {
            project(
                &platform.router,
                &platform.operator,
                &format!("acme-{round}"),
            )
            .await;
        }
    };
    tokio::join!(runs, models, deploys, acts, refusals, projects);
    assert_eq!(numbered(&platform.database).await, 1 + ROUNDS);
    let kinds: Vec<String> = sqlx::query_scalar("SELECT DISTINCT kind FROM record_entry")
        .fetch_all(&platform.database.admin)
        .await
        .unwrap();
    for kind in WRITTEN {
        assert!(kinds.iter().any(|each| each == kind), "{kind} in {kinds:?}");
    }
}
