//! Runs against conductor's own migrations in PostgreSQL 18, as the application role: handing them
//! out, the sessions a run's end tells, and, in `calls`, the calls a run asks for. Each test's name
//! ends in `in_postgres`, so `moon run repo:integration` runs them apart.

mod calls;

use std::sync::Mutex;

use crate::database::testing::{Database, PROJECT, database, run};
use crate::database::{StoreError, Work};
use crate::governance::ToolName;
use crate::ids::{AgentSessionId, ProjectId, RunId};
use crate::record::PgRecord;

use super::adapters::postgres::PgRuns;
use super::application::{FinishError, fail, finish_run};
use super::domain::Outcome;
use super::ports::{Finish, Pending, RunStore, Sessions};

const SESSION: &str = "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f";

#[tokio::test]
async fn hands_out_only_a_queued_run_and_only_once_in_postgres() {
    let database = database().await;
    let project = ProjectId::parse(PROJECT).unwrap();
    let runs = PgRuns::new(database.app.clone());
    run(&database, PROJECT, "waiting").await;
    assert_eq!(runs.claim(&project).await.unwrap(), None);
    let queued = run(&database, PROJECT, "queued").await;
    let tasks: Vec<_> = (0..8)
        .map(|_| {
            let (runs, project) = (runs.clone(), project.clone());
            tokio::spawn(async move { runs.claim(&project).await.unwrap() })
        })
        .collect();
    let mut won = Vec::new();
    for task in tasks {
        won.extend(task.await.unwrap());
    }
    assert_eq!(won.len(), 1);
    assert_eq!(won[0].run, queued);
    assert_eq!(runs.claim(&project).await.unwrap(), None);
}

/// Sessions that remember each step told its run ended, or refuse to be told.
#[derive(Default)]
struct Told {
    steps: Mutex<Vec<(String, String)>>,
    refuses: bool,
}

impl Sessions for Told {
    fn run_ended<'a>(
        &'a self,
        _work: &'a mut Work,
        _project: &'a ProjectId,
        (session, step): (&'a AgentSessionId, &'a str),
    ) -> Pending<'a, ()> {
        if self.refuses {
            return Box::pin(std::future::ready(Err(StoreError::Unknown(
                "refused".to_owned(),
            ))));
        }
        let told = (session.to_string(), step.to_owned());
        self.steps.lock().unwrap().push(told);
        Box::pin(std::future::ready(Ok(())))
    }
}

/// A run of `project` in `state`, started by `SESSION`'s step `step`.
async fn of_session(database: &Database, state: &str, step: &str) -> RunId {
    let run = run(database, PROJECT, state).await;
    sqlx::query("UPDATE run SET session_id = $2::uuid, session_step = $3 WHERE id = $1::uuid")
        .bind(run.as_str())
        .bind(SESSION)
        .bind(step)
        .execute(&database.admin)
        .await
        .unwrap();
    run
}

async fn state(database: &Database, run: &RunId) -> String {
    sqlx::query_scalar("SELECT state FROM run WHERE id = $1::uuid")
        .bind(run.as_str())
        .fetch_one(&database.admin)
        .await
        .unwrap()
}

fn succeeded() -> Finish<'static> {
    Finish {
        outcome: Outcome::Succeeded,
        output: "{}",
        startup_micros: 1,
    }
}

#[tokio::test]
async fn a_run_a_session_started_tells_it_when_it_ends_in_the_same_transaction_in_postgres() {
    let database = database().await;
    let project = ProjectId::parse(PROJECT).unwrap();
    let (runs, record) = (
        PgRuns::new(database.app.clone()),
        PgRecord::new(database.app.clone()),
    );
    let running = of_session(&database, "running", "t1/a1/c1").await;
    let refusing = Told {
        refuses: true,
        ..Told::default()
    };
    let refused = finish_run((&runs, &refusing), &record, &project, &running, succeeded()).await;
    assert!(matches!(refused, Err(FinishError::Store(_))), "{refused:?}");
    assert_eq!(state(&database, &running).await, "running");
    let told = Told::default();
    finish_run((&runs, &told), &record, &project, &running, succeeded())
        .await
        .unwrap();
    assert_eq!(state(&database, &running).await, "succeeded");
    let queued = of_session(&database, "queued", "t1/a1/c2").await;
    let alone = run(&database, PROJECT, "waiting").await;
    let tools = [ToolName::parse("add_note").unwrap()];
    let failed = fail((&runs, &told), &project, &tools, "revoked")
        .await
        .unwrap();
    assert_eq!(failed.len(), 2);
    assert!(failed.contains(&queued) && failed.contains(&alone));
    assert_eq!(
        *told.steps.lock().unwrap(),
        [
            (SESSION.to_owned(), "t1/a1/c1".to_owned()),
            (SESSION.to_owned(), "t1/a1/c2".to_owned())
        ]
    );
}
