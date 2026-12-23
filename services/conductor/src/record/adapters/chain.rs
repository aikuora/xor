//! Each project's chain of entries in conductor's PostgreSQL: every entry takes its project's next
//! `seq` from the project's chain head, whose row its transaction then holds until it commits, so a
//! project's entries are numbered in the order they commit, with no gap, and the feed's writer is
//! told of the project at commit.
//!
//! Since the head's row is held from a transaction's first append until it commits, a transaction
//! takes every other lock it needs before its first append: one that waited for a row after taking
//! the head could wait for a transaction that waits for the head.

use sqlx::{Connection, PgConnection};

use crate::database::StoreError;
use crate::ids::{OperatorId, PersonId, ProjectId, RevocationId, RunId, StepId, VersionId};

use super::super::ports::NewEntry;

/// The project's chain head, made at its first append and moved by each one after, as `head`; and
/// its id sent on the channel `xor_record`, which PostgreSQL delivers at commit, once per project
/// and transaction, and drops with a transaction or savepoint rolled back.
macro_rules! next_seq {
    () => {
        "WITH head AS (
             INSERT INTO chain_head (project_id, seq) VALUES ($1::uuid, 1)
             ON CONFLICT (project_id) DO UPDATE SET seq = chain_head.seq + 1
             RETURNING seq),
         told AS (SELECT pg_notify('xor_record', $1)) "
    };
}

/// Appends an entry with its project's next `seq`, then, as `ON CONFLICT` says, whatever it does
/// when one it would repeat exists.
macro_rules! insert_entry {
    ($conflict:literal) => {
        concat!(
            next_seq!(),
            "INSERT INTO record_entry
                 (project_id, run_id, kind, connector, method, path, outcome, content_id, issuer,
                  subject, person_id, revocation_id, sequence, session_id, session_step, agent,
                  provider, provider_kind, model, finish, step_id, asked_by, approved_by,
                  tree_version, node, operator_id, version_id, seq)
             SELECT $1::uuid, $2::uuid, $3, $4, $5, $6, $7, $8, $9, $10, $11::uuid, $12::uuid,
                    $13, $14::uuid, $15, $16, $17, $18, $19, $20, $21::uuid, $22::uuid,
                    $23::uuid, $24, $25, $26::uuid, $27::uuid, head.seq
             FROM head, told ",
            $conflict,
            " RETURNING id"
        )
    };
}

/// Appends an entry marking the external call recorded as the entry `$2` uncertain, with its run,
/// where it went, its sequence and its step, unless one already ends that call.
pub const UNCERTAIN: &str = concat!(
    next_seq!(),
    "INSERT INTO record_entry
         (project_id, run_id, kind, connector, method, path, sequence, step_id, seq)
     SELECT c.project_id, c.run_id, 'external_call.uncertain', c.connector, c.method, c.path,
            c.sequence, c.step_id, head.seq
     FROM record_entry c, head, told WHERE c.id = $2 AND c.kind = 'external_call'
     ON CONFLICT DO NOTHING"
);

/// Whether an entry is appended whatever is recorded, or only when none it would repeat is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appending {
    Always,
    Once,
}

/// Appends `entry` and its content on `connection`, the transaction of whoever commits it, and
/// returns the entry's id; `None` when it appends `Once` and an entry it would repeat is recorded.
/// Such an entry takes no `seq`, keeps no content and tells no one, all undone with the savepoint
/// it was tried in, which also lets the head go when this transaction held it no earlier.
pub async fn append(
    connection: &mut PgConnection,
    project: &ProjectId,
    (entry, appending): (NewEntry<'_>, Appending),
) -> Result<Option<i64>, StoreError> {
    if appending == Appending::Always {
        return written(connection, project, &entry, insert_entry!("")).await;
    }
    let mut tried = connection.begin().await?;
    let insert = insert_entry!("ON CONFLICT DO NOTHING");
    let id = written(&mut tried, project, &entry, insert).await?;
    if id.is_some() {
        tried.commit().await?;
    } else {
        tried.rollback().await?;
    }
    Ok(id)
}

/// Writes `entry` and its content with `insert`: the entry's id, or `None` when `insert` did
/// nothing.
async fn written(
    connection: &mut PgConnection,
    project: &ProjectId,
    entry: &NewEntry<'_>,
    insert: &'static str,
) -> Result<Option<i64>, StoreError> {
    let content: Option<i64> = match entry.content {
        Some(body) => Some(
            sqlx::query_scalar(
                "INSERT INTO record_content (project_id, body) VALUES ($1::uuid, $2)
                 RETURNING id",
            )
            .bind(project.as_str())
            .bind(body)
            .fetch_one(&mut *connection)
            .await?,
        ),
        None => None,
    };
    let model = entry.model;
    Ok(sqlx::query_scalar(insert)
        .bind(project.as_str())
        .bind(entry.run.map(RunId::as_str))
        .bind(entry.kind.as_str())
        .bind(entry.endpoint.map(|endpoint| endpoint.connector.as_str()))
        .bind(entry.endpoint.map(|endpoint| endpoint.method.as_str()))
        .bind(entry.endpoint.map(|endpoint| endpoint.path.as_str()))
        .bind(entry.outcome)
        .bind(content)
        .bind(entry.person.map(|person| person.issuer))
        .bind(entry.person.map(|person| person.subject))
        .bind(entry.actor.map(PersonId::as_str))
        .bind(entry.revocation.map(RevocationId::as_str))
        .bind(entry.sequence)
        .bind(model.map(|call| call.session.as_str()))
        .bind(model.map(|call| call.step.as_str()))
        .bind(model.map(|call| call.agent.as_str()))
        .bind(model.map(|call| call.provider.name.as_str()))
        .bind(model.map(|call| call.provider.kind.as_str()))
        .bind(model.map(|call| call.model.as_str()))
        .bind(entry.finish)
        .bind(entry.step.map(StepId::as_str))
        .bind(entry.asked.map(PersonId::as_str))
        .bind(entry.approved_by.map(PersonId::as_str))
        .bind(
            entry
                .tree
                .map(|(version, _)| i32::try_from(version).unwrap_or(i32::MAX)),
        )
        .bind(entry.tree.map(|(_, node)| node))
        .bind(entry.operator.map(OperatorId::as_str))
        .bind(entry.version.map(VersionId::as_str))
        .fetch_optional(&mut *connection)
        .await?)
}
