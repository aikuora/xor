//! The event feed against conductor's migrations in PostgreSQL 18, in tests whose names end in
//! `in_postgres`: writers copying while projects commit, the cursors' rule on every route with
//! retention, the streams, and what an operator and an event may never see. Every answer is
//! checked against the events contract.

mod cursors;
mod isolation;
mod streams;
mod writers;

use serde_json::Value;
use sqlx::{ConnectOptions, PgConnection};

use crate::database::Work;
use crate::database::testing::Database;
use crate::identity::tests::{Answer, Call, Platformed};
use crate::ids::{OperatorId, ProjectId};
use crate::platform::testing::ORIGIN;
use crate::record::{Change, EntryKind, PgRecord, record_change};

use super::adapters::copy::expire;
use super::adapters::writer::feed;

const EVENTS: &str = "external/events.openapi.json";
const PAGE: &str = "/v1/events";
const PROJECT_PAGE: &str = "/v1/projects/{project_id}/events";
const STREAM: &str = "/v1/events/stream";
/// A day, the shortest retention, in seconds.
const DAY: f64 = 86_400.0;

/// A connection of its own, as the writer has.
async fn own(database: &Database) -> PgConnection {
    database.app.connect_options().connect().await.unwrap()
}

/// Copies every entry not yet in the feed, as the elected writer does.
async fn fed(database: &Database) {
    let mut connection = own(database).await;
    feed(&database.app, &mut connection, ORIGIN).await.unwrap();
}

/// Deletes the events fed more than a day ago, as retention does, once those up to `position` were
/// fed two days ago.
async fn expired_up_to(database: &Database, position: i64) {
    sqlx::query("UPDATE event SET fed_at = now() - interval '2 days' WHERE position <= $1")
        .bind(position)
        .execute(&database.admin)
        .await
        .unwrap();
    expire(&mut own(database).await, DAY).await.unwrap();
}

/// The operator that runs `project`, as the superuser reads it.
async fn operator_of(database: &Database, project: &str) -> OperatorId {
    let id: String =
        sqlx::query_scalar("SELECT operator_id::text FROM project WHERE project_id = $1::uuid")
            .bind(project)
            .fetch_one(&database.admin)
            .await
            .unwrap();
    OperatorId::parse(&id).unwrap()
}

/// Records `count` entries in `project`, each in its own transaction, as its operator.
async fn recorded(database: &Database, project: &str, count: usize) {
    let store = PgRecord::new(database.app.clone());
    let operator = operator_of(database, project).await;
    let project = ProjectId::parse(project).unwrap();
    for _ in 0..count {
        let mut work = Work::begin(&database.app, &project).await.unwrap();
        let change = Change {
            operator: Some(&operator),
            ..Change::default()
        };
        record_change(
            &store,
            &mut work,
            &project,
            (EntryKind::ProjectCreated, change),
        )
        .await
        .unwrap();
        work.commit().await.unwrap();
    }
}

/// How many numbered entries every project keeps, as the superuser counts them.
async fn entries(database: &Database) -> usize {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM record_entry WHERE seq IS NOT NULL")
        .fetch_one(&database.admin)
        .await
        .unwrap();
    usize::try_from(count).unwrap()
}

/// The project an event's source names.
fn project_of(event: &Value) -> &str {
    let source = event["source"].as_str().unwrap();
    source.rsplit('/').next().unwrap()
}

/// An event's `position`, or its `seq`, as a number.
fn number(event: &Value, cursor: &str) -> i64 {
    event[cursor].as_str().unwrap().parse().unwrap()
}

impl Platformed {
    /// A page of the events of `project`, or of every project of the operator whose credential is
    /// `credential`, as `query` asks.
    async fn page(&self, credential: &str, project: Option<&str>, query: &str) -> Answer {
        let call = match project {
            Some(project) => Call::new("GET", PROJECT_PAGE, &[project]),
            None => Call::new("GET", PAGE, &[]),
        };
        let call = Call {
            query,
            ..call.with_token(credential)
        };
        self.send_to(&self.router, EVENTS, call).await
    }

    /// Every event of `project`, or of every project of this platform's operator, page by page.
    async fn events(&self, project: Option<&str>) -> Vec<Value> {
        let cursor = if project.is_some() { "seq" } else { "position" };
        let (mut events, mut query) = (Vec::new(), "?limit=3".to_owned());
        loop {
            let answer = self.page(&self.operator, project, &query).await;
            assert_eq!(
                answer.status,
                200,
                "{}",
                String::from_utf8_lossy(&answer.body)
            );
            let page = answer.json();
            let got = page["events"].as_array().unwrap().clone();
            if got.is_empty() {
                return events;
            }
            let next = page["next"].as_str().unwrap();
            assert_eq!(number(got.last().unwrap(), cursor).to_string(), next);
            query = format!("?limit=3&after={next}");
            events.extend(got);
        }
    }
}
