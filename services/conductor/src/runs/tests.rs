//! Handing out runs against conductor's own migrations in PostgreSQL 18, as the application role.
//! Each test's name ends in `in_postgres`, so `moon run repo:integration` runs them apart.

use crate::database::testing::{PROJECT, database, run};
use crate::ids::ProjectId;

use super::adapters::postgres::PgRuns;
use super::ports::RunStore;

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
