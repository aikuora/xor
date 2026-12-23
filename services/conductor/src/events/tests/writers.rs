//! Writers: two copying at once while many projects commit give each event a position after every
//! one committed before it, so a reader that follows positions misses none and reads each project
//! in `seq` order; and one replica is elected to write at a time, another taking over once its
//! connection ends.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::future::join_all;
use serde_json::Value;

use crate::database::testing::Database;
use crate::identity::tests::{Platformed, platformed, project};
use crate::platform::testing::ORIGIN;

use super::super::adapters::writer::{feed, serve_feed};
use super::super::domain::Retention;
use super::{entries, fed, number, own, project_of, recorded};

/// The projects that commit at once, and how many entries each commits.
const PROJECTS: usize = 4;
const ENTRIES: usize = 12;
/// How often a test looks whether the elected writer copied.
const POLL: Duration = Duration::from_millis(50);

/// Copies on a connection of its own, as a writer does, until a pass begun once `committed` held.
async fn copying(database: &Database, committed: &AtomicBool) {
    let mut connection = own(database).await;
    loop {
        let last = committed.load(Ordering::SeqCst);
        feed(&database.app, &mut connection, ORIGIN).await.unwrap();
        if last {
            return;
        }
    }
}

/// Follows the engine's events by position, 7 at a time, until a page read once `copied` held is
/// empty: every event read.
async fn following(platform: &Platformed, copied: &AtomicBool) -> Vec<Value> {
    let (mut followed, mut after) = (Vec::new(), 0);
    loop {
        let ended = copied.load(Ordering::SeqCst);
        let query = format!("?after={after}&limit=7");
        let page = platform.page(&platform.operator, None, &query).await.json();
        let got = page["events"].as_array().unwrap().clone();
        after = page["next"].as_str().unwrap().parse().unwrap();
        if got.is_empty() && ended {
            return followed;
        }
        followed.extend(got);
    }
}

#[tokio::test]
async fn two_writers_at_once_give_each_event_a_position_after_every_one_committed_before_it_in_postgres()
 {
    let platform = platformed().await;
    let mut projects = vec![platform.project.clone()];
    for round in 1..PROJECTS {
        let name = format!("acme-{round}");
        projects.push(project(&platform.router, &platform.operator, &name).await.0);
    }
    let database = &platform.database;
    let (committed, copied) = (AtomicBool::new(false), AtomicBool::new(false));
    let commits = async {
        join_all(
            projects
                .iter()
                .map(|each| recorded(database, each, ENTRIES)),
        )
        .await;
        committed.store(true, Ordering::SeqCst);
    };
    let writing = async {
        tokio::join!(copying(database, &committed), copying(database, &committed));
        copied.store(true, Ordering::SeqCst);
    };
    let ((), (), followed) = tokio::join!(commits, writing, following(&platform, &copied));
    let positions: Vec<i64> = followed
        .iter()
        .map(|event| number(event, "position"))
        .collect();
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "{positions:?}"
    );
    assert_eq!(
        followed,
        platform.events(None).await,
        "the follower missed none"
    );
    let mut seqs: HashMap<&str, Vec<i64>> = HashMap::new();
    for event in &followed {
        seqs.entry(project_of(event))
            .or_default()
            .push(number(event, "seq"));
    }
    assert_eq!(seqs.len(), PROJECTS);
    for (each, seqs) in seqs {
        let count = i64::try_from(seqs.len()).unwrap();
        assert_eq!(seqs, (1..=count).collect::<Vec<_>>(), "{each}");
    }
    assert_eq!(followed.len(), entries(database).await);
}

/// The processes holding the feed's session lock.
async fn electees(platform: &Platformed) -> Vec<i32> {
    sqlx::query_scalar(
        "SELECT DISTINCT pid FROM pg_locks WHERE locktype = 'advisory' AND granted
         AND objsubid = 1 AND objid = (hashtext('xor.feed')::bigint & 4294967295)::oid",
    )
    .fetch_all(&platform.database.admin)
    .await
    .unwrap()
}

#[tokio::test]
async fn one_replica_writes_at_a_time_and_another_takes_over_once_its_connection_ends_in_postgres()
{
    let platform = platformed().await;
    let replicas: Vec<_> = (0..2)
        .map(|_| {
            let pool = platform.database.app.clone();
            tokio::spawn(serve_feed(pool, ORIGIN.to_owned(), Retention::default()))
        })
        .collect();
    while platform.events(None).await.len() < entries(&platform.database).await {
        tokio::time::sleep(POLL).await;
    }
    let elected = electees(&platform).await;
    assert_eq!(elected.len(), 1, "{elected:?}");
    sqlx::query("SELECT pg_terminate_backend($1)")
        .bind(elected[0])
        .execute(&platform.database.admin)
        .await
        .unwrap();
    recorded(&platform.database, &platform.project, 1).await;
    while platform.events(None).await.len() < entries(&platform.database).await {
        tokio::time::sleep(POLL).await;
    }
    let now = electees(&platform).await;
    assert_eq!(now.len(), 1, "{now:?}");
    assert_ne!(now, elected);
    for replica in replicas {
        replica.abort();
    }
    fed(&platform.database).await;
    let copied = platform.events(None).await.len();
    assert_eq!(
        copied,
        entries(&platform.database).await,
        "nothing was copied twice"
    );
}
