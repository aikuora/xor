//! The sealed credentials' store against vault's own migrations in PostgreSQL 18: each project
//! sees only its own credentials and tickets, and a ticket stays spent after its credential is
//! deleted.

use protocol::Purpose;

use crate::database::testing::{OTHER_PROJECT, PROJECT, database, project};

use super::adapters::postgres::PgSealed;
use super::domain::{Entry, Envelope};
use super::ports::{SealedStore, Stored};

const KEY: &str = "00000000-0000-4000-8000-000000000001";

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
    assert_eq!(store.sealed(&other, &notes).await.unwrap(), None);
    assert!(!store.spent(&other, ticket).await.unwrap());
    assert!(!store.delete(&other, &notes).await.unwrap());
    assert_eq!(
        store.sealed(&project(PROJECT), &notes).await.unwrap(),
        Some(envelope(ticket))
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
    assert_eq!(store.sealed(&project, &notes).await.unwrap(), None);
}
