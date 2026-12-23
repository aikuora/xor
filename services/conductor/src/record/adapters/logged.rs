//! The entries recorded after a number of a project's chain, read in the caller's transaction
//! confined to that project, without the columns that may hold personal data: a request's path,
//! and the issuer and subject of a refused sign-in.

use sqlx::{FromRow, PgConnection};

use crate::database::StoreError;

use super::super::domain::{Declared, Logged, Named};

/// The numbered entries after `$1`, at most `$2`, in their chain's order.
const LOGGED: &str = "
    SELECT id, seq, kind,
           to_char(recorded_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"') AS at,
           run_id::text AS run, step_id::text AS step, person_id::text AS person,
           asked_by::text AS asked_by, approved_by::text AS approved_by,
           operator_id::text AS operator, version_id::text AS version,
           revocation_id::text AS revocation, session_id::text AS session, session_step,
           content_id, sequence, agent, connector, method, provider, provider_kind, model,
           outcome, finish, tree_version, node
    FROM record_entry WHERE seq > $1 ORDER BY seq LIMIT $2";

/// An entry as `LOGGED` reads it.
#[derive(FromRow)]
struct Row {
    id: i64,
    seq: i64,
    kind: String,
    at: String,
    run: Option<String>,
    step: Option<String>,
    person: Option<String>,
    asked_by: Option<String>,
    approved_by: Option<String>,
    operator: Option<String>,
    version: Option<String>,
    revocation: Option<String>,
    session: Option<String>,
    session_step: Option<String>,
    content_id: Option<i64>,
    sequence: Option<i32>,
    agent: Option<String>,
    connector: Option<String>,
    method: Option<String>,
    provider: Option<String>,
    provider_kind: Option<String>,
    model: Option<String>,
    outcome: Option<String>,
    finish: Option<String>,
    tree_version: Option<i32>,
    node: Option<String>,
}

impl From<Row> for Logged {
    fn from(row: Row) -> Self {
        Self {
            id: row.id,
            seq: row.seq,
            kind: row.kind,
            recorded_at: row.at,
            ids: Named {
                run: row.run,
                step: row.step,
                person: row.person,
                asked_by: row.asked_by,
                approved_by: row.approved_by,
                operator: row.operator,
                version: row.version,
                revocation: row.revocation,
                session: row.session,
                session_step: row.session_step,
            },
            content: row.content_id,
            sequence: row.sequence,
            names: Declared {
                agent: row.agent,
                connector: row.connector,
                method: row.method,
                provider: row.provider.zip(row.provider_kind),
                model: row.model,
            },
            outcome: row.outcome,
            finish: row.finish,
            tree: row.tree_version.zip(row.node),
        }
    }
}

/// The entries the project recorded after `after` in its chain, at most `limit`, in order.
pub async fn logged(
    connection: &mut PgConnection,
    after: i64,
    limit: u32,
) -> Result<Vec<Logged>, StoreError> {
    let rows: Vec<Row> = sqlx::query_as(LOGGED)
        .bind(after)
        .bind(i64::from(limit))
        .fetch_all(connection)
        .await?;
    Ok(rows.into_iter().map(Logged::from).collect())
}
