//! The sealed credentials' store against vault's own migrations in PostgreSQL 18: each project
//! sees only its own credentials, tickets and spent requests, a ticket stays spent after its
//! credential is deleted, and a request is spent once, and forgotten once no check accepts it.

use protocol::Purpose;

use crate::database::testing::{OTHER_PROJECT, PROJECT, database, project};
use crate::ids::ProjectId;

use super::adapters::postgres::PgSealed;
use super::domain::{Entry, Envelope, Spending};
use super::ports::{SealedStore, Spent, Stored};

const KEY: &str = "00000000-0000-4000-8000-000000000001";

/// A moment, in seconds since the Unix epoch, every request of these tests is checked at.
const NOW: i64 = 1_800_000_000;

/// A request of id `n`, which a check accepts until `until`.
fn spending(n: u8, until: i64) -> Spending {
    Spending {
        jti: format!("7b1e2c3d-4f5a-4b6c-8d7e-9f0a1b2c3d{n:02x}"),
        until,
    }
}

/// What a new request of id `n` finds of `entry` in `project`, spending it.
async fn opened(store: &PgSealed, project: &ProjectId, entry: &Entry, n: u8) -> Option<Envelope> {
    match store
        .spend(project, entry, &spending(n, NOW + 60), NOW)
        .await
    {
        Ok(Spent::Now(sealed)) => sealed,
        other => panic!("request {n} was not spent now: {other:?}"),
    }
}

fn envelope(ticket: &str) -> Envelope {
    Envelope {
        key: KEY.to_owned(),
        ticket: ticket.to_owned(),
        kind: None,
        enc: vec![1; 32],
        ciphertext: vec![2; 34],
    }
}

/// A project key row for `project`, as the superuser writes it, since a sealed credential names
/// its project's key.
async fn with_key(admin: &sqlx::PgPool, project: &str) {
    sqlx::query(
        "INSERT INTO project_key (project_id, key_id, public_key, wrapped_private_key)
         VALUES ($1::uuid, $2::uuid, $3, 'vault:v1:wrapped')",
    )
    .bind(project)
    .bind(KEY)
    .bind(vec![3_u8; 32])
    .execute(admin)
    .await
    .unwrap();
}

#[tokio::test]
async fn sealed_credentials_are_isolated_between_projects_in_postgres() {
    let database = database().await;
    with_key(&database.admin, PROJECT).await;
    let store = PgSealed::new(database.app.clone());
    let notes = Entry::new(Purpose::Connector, "notes").unwrap();
    let ticket = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c01";
    let kept = store
        .keep(&project(PROJECT), &notes, &envelope(ticket))
        .await;
    assert_eq!(kept.unwrap(), Some(Stored::Created));
    let other = project(OTHER_PROJECT);
    assert_eq!(opened(&store, &other, &notes, 1).await, None);
    assert!(!store.spent(&other, ticket).await.unwrap());
    assert!(!store.delete(&other, &notes).await.unwrap());
    assert_eq!(
        opened(&store, &project(PROJECT), &notes, 1).await,
        Some(envelope(ticket)),
        "the other project spending the same id spends nothing of this one"
    );
    let written = sqlx::query(
        "INSERT INTO spent_ticket (project_id, ticket) VALUES ($1::uuid, gen_random_uuid())",
    )
    .bind(PROJECT)
    .execute(&database.app)
    .await;
    assert!(
        written.is_err(),
        "a row outside the current project was written"
    );
}

#[tokio::test]
async fn spent_tickets_survive_a_deletion_in_postgres() {
    let database = database().await;
    with_key(&database.admin, PROJECT).await;
    let store = PgSealed::new(database.app.clone());
    let (project, notes) = (
        project(PROJECT),
        Entry::new(Purpose::Connector, "notes").unwrap(),
    );
    let ticket = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c02";
    assert_eq!(
        store
            .keep(&project, &notes, &envelope(ticket))
            .await
            .unwrap(),
        Some(Stored::Created)
    );
    assert!(store.delete(&project, &notes).await.unwrap());
    assert!(store.spent(&project, ticket).await.unwrap());
    assert_eq!(
        store
            .keep(&project, &notes, &envelope(ticket))
            .await
            .unwrap(),
        None
    );
    assert_eq!(opened(&store, &project, &notes, 1).await, None);
}

#[tokio::test]
async fn a_request_is_spent_once_and_forgotten_once_no_check_accepts_it_in_postgres() {
    let database = database().await;
    with_key(&database.admin, PROJECT).await;
    let store = PgSealed::new(database.app.clone());
    let (project, notes) = (
        project(PROJECT),
        Entry::new(Purpose::Connector, "notes").unwrap(),
    );
    let ticket = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c03";
    let kept = store.keep(&project, &notes, &envelope(ticket)).await;
    assert_eq!(kept.unwrap(), Some(Stored::Created));
    assert_eq!(
        opened(&store, &project, &notes, 1).await,
        Some(envelope(ticket))
    );
    let (first, second, third) = (
        spending(1, NOW + 60),
        spending(2, NOW + 10),
        spending(3, NOW + 90),
    );
    let again = store.spend(&project, &notes, &first, NOW + 1).await;
    assert_eq!(again.unwrap(), Spent::Already);
    let later = store.spend(&project, &notes, &second, NOW).await;
    assert!(matches!(later.unwrap(), Spent::Now(Some(_))));
    let rows = || {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM spent_request")
            .fetch_one(&database.admin)
    };
    assert_eq!(rows().await.unwrap(), 2);
    let past = store.spend(&project, &notes, &third, NOW + 30).await;
    assert!(matches!(past.unwrap(), Spent::Now(Some(_))));
    assert_eq!(
        rows().await.unwrap(),
        2,
        "request 2 is forgotten once its time passed, and 1 and 3 kept"
    );
    let written = sqlx::query(
        "INSERT INTO spent_request (project_id, jti, expires_at)
         VALUES ($1::uuid, gen_random_uuid(), now())",
    )
    .bind(OTHER_PROJECT)
    .execute(&database.app)
    .await;
    assert!(
        written.is_err(),
        "a spent request outside the project was written"
    );
}
