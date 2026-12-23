//! Sessions and their events in conductor's PostgreSQL, each query confined to its project, and
//! live text sent with `NOTIFY` to every replica's listening connection.

use serde_json::json;
use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};

use crate::database::{StoreError, Work, in_project, unknown};
use crate::ids::{AgentSessionId, PersonId, ProjectId};

use super::super::domain::{Event, Kept, ModelStep, SessionState, message_origin};
use super::super::ports::{Held, Live, Posted, SessionStore, SessionView, ToolTrace};

/// The channel that tells every replica a turn was queued.
pub const TURNS_CHANNEL: &str = "xor_turns";
/// The channel that tells every replica a session kept an event, naming its project, session and
/// sequence.
pub const EVENTS_CHANNEL: &str = "xor_session_events";
/// The channel live text pieces travel on, each naming its project, session and session step.
pub const PIECES_CHANNEL: &str = "xor_session_pieces";

/// A session's columns as its routes read them.
macro_rules! session_columns {
    () => {
        "id::text AS id, person_id::text AS person_id, agent, state, last_seq,
         to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at"
    };
}

/// An event's columns.
macro_rules! event_columns {
    () => {
        "seq, turn, body::text AS body,
         to_char(at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS at"
    };
}

#[derive(Clone)]
pub struct PgAgents {
    pub(super) pool: PgPool,
}

impl PgAgents {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn session(row: &PgRow) -> Result<SessionView, StoreError> {
    let id: String = row.try_get("id")?;
    let state: String = row.try_get("state")?;
    let person: Option<String> = row.try_get("person_id")?;
    Ok(SessionView {
        id: AgentSessionId::parse(&id).map_err(|error| unknown(&error.0))?,
        person: person
            .map(|person| PersonId::parse(&person).map_err(|error| unknown(&error.0)))
            .transpose()?,
        agent: row.try_get("agent")?,
        state: SessionState::parse(&state).ok_or_else(|| unknown(&state))?,
        last_seq: row.try_get("last_seq")?,
        created_at: row.try_get("created_at")?,
    })
}

pub(super) fn kept(row: &PgRow) -> Result<Kept, StoreError> {
    let body: String = row.try_get("body")?;
    let turn: i32 = row.try_get("turn")?;
    Ok(Kept {
        seq: row.try_get("seq")?,
        turn: u32::try_from(turn).map_err(|_| unknown(&turn.to_string()))?,
        at: row.try_get("at")?,
        event: serde_json::from_str(&body).map_err(|error| unknown(&error.to_string()))?,
    })
}

/// The session's events after `after`, at most `limit`, in order, as part of `work`.
pub(super) async fn events_in(
    work: &mut Work,
    id: &AgentSessionId,
    (after, limit): (i64, u32),
) -> Result<Vec<Kept>, StoreError> {
    let rows = sqlx::query(concat!(
        "SELECT ",
        event_columns!(),
        " FROM session_event WHERE session_id = $1::uuid AND seq > $2 ORDER BY seq LIMIT $3"
    ))
    .bind(id.as_str())
    .bind(after)
    .bind(i64::from(limit))
    .fetch_all(work.connection())
    .await?;
    rows.iter().map(kept).collect()
}

/// Keeps `event` as the session's next event, on `connection`, whose transaction holds the
/// session's row, and tells every replica's streams of the session, once it commits.
pub(super) async fn insert_event(
    connection: &mut PgConnection,
    (project, session): (&ProjectId, &AgentSessionId),
    (turn, origin): (i32, &str),
    (seq, event): (i64, &Event),
) -> Result<(), StoreError> {
    let body = serde_json::to_string(event).map_err(|error| unknown(&error.to_string()))?;
    sqlx::query(
        "WITH kept AS (
             INSERT INTO session_event (project_id, session_id, seq, turn, kind, body, origin)
             VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6::jsonb, $7) RETURNING seq)
         SELECT pg_notify($8, json_build_object('project_id', $1, 'session_id', $2, 'seq', $3)::text)
         FROM kept",
    )
    .bind(project.as_str())
    .bind(session.as_str())
    .bind(seq)
    .bind(turn)
    .bind(event.kind())
    .bind(body)
    .bind(origin)
    .bind(EVENTS_CHANNEL)
    .execute(connection)
    .await?;
    Ok(())
}

/// Tells every replica, once the transaction on `connection` commits, that a turn was queued.
pub(super) async fn queued(connection: &mut PgConnection) -> Result<(), StoreError> {
    sqlx::query("SELECT pg_notify($1, '')")
        .bind(TURNS_CHANNEL)
        .execute(connection)
        .await?;
    Ok(())
}

/// The sequence of the message `origin` of `session`, if it was kept.
async fn message_seq(
    connection: &mut PgConnection,
    session: &AgentSessionId,
    origin: &str,
) -> Result<Option<i64>, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT seq FROM session_event WHERE session_id = $1::uuid AND origin = $2",
    )
    .bind(session.as_str())
    .bind(origin)
    .fetch_optional(connection)
    .await?)
}

/// Each tool call of a session with whether a call of its run waited and its result, if any, by
/// its tool call id; only the tool's name, the result's state and the error's code are read, never
/// an input or output.
const TOOL_STEPS: &str = "
    SELECT c.body->>'tool_call_id' AS step, c.body->>'tool' AS tool,
           CASE WHEN r.seq IS NOT NULL THEN r.body->>'state'
                WHEN EXISTS (SELECT 1 FROM session_event AS w
                             WHERE w.session_id = c.session_id AND w.kind = 'tool_waiting'
                               AND w.body->>'tool_call_id' = c.body->>'tool_call_id')
                THEN 'waiting' ELSE 'called' END AS state,
           to_char(c.at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS start,
           (extract(epoch FROM r.at - c.at) * 1000)::bigint AS took,
           r.body->'error'->>'code' AS code
    FROM session_event AS c
    LEFT JOIN session_event AS r ON r.session_id = c.session_id AND r.kind = 'tool_result'
         AND r.body->>'tool_call_id' = c.body->>'tool_call_id'
    WHERE c.session_id = $1::uuid AND c.kind = 'tool_call'
    ORDER BY c.seq";

fn tool_step(row: &PgRow) -> Result<ToolTrace, StoreError> {
    Ok(ToolTrace {
        step: row.try_get("step")?,
        tool: row.try_get("tool")?,
        state: row.try_get("state")?,
        start: row.try_get("start")?,
        duration_ms: row.try_get("took")?,
        error_code: row.try_get("code")?,
    })
}

/// The next turn of an idle session, begun: queued, with nothing of the last one left.
const BEGIN_TURN: &str = "
    UPDATE session SET turn = turn + 1, state = 'working', last_seq = last_seq + 1, offered = NULL,
        model_step = NULL, shown = false, run_ended = NULL, held = false,
        lease_until = '-infinity', abandoned = 0, turn_began = now(), released_at = NULL,
        waited = '0'
    WHERE id = $1::uuid RETURNING turn, last_seq";

/// Begins the session's next turn with the message `message`, kept as its first event, and tells
/// every replica it is queued; the message's sequence.
async fn begin_turn(
    connection: &mut PgConnection,
    (project, id): (&ProjectId, &AgentSessionId),
    (message, text): (&str, &str),
) -> Result<i64, StoreError> {
    let (turn, seq): (i32, i64) = sqlx::query_as(BEGIN_TURN)
        .bind(id.as_str())
        .fetch_one(&mut *connection)
        .await?;
    let event = Event::Message {
        id: message.to_owned(),
        text: text.to_owned(),
    };
    let origin = message_origin(message);
    insert_event(connection, (project, id), (turn, &origin), (seq, &event)).await?;
    queued(connection).await?;
    Ok(seq)
}

impl SessionStore for PgAgents {
    async fn begin(&self, project: &ProjectId) -> Result<Work, StoreError> {
        Work::begin(&self.pool, project).await
    }

    async fn open(
        &self,
        work: &mut Work,
        project: &ProjectId,
        agent: &str,
        person: &PersonId,
    ) -> Result<AgentSessionId, StoreError> {
        let id: String = sqlx::query_scalar(
            "INSERT INTO session (project_id, agent, person_id) VALUES ($1::uuid, $2, $3::uuid)
             RETURNING id::text",
        )
        .bind(project.as_str())
        .bind(agent)
        .bind(person.as_str())
        .fetch_one(work.connection())
        .await?;
        AgentSessionId::parse(&id).map_err(|error| unknown(&error.0))
    }

    async fn read(
        &self,
        project: &ProjectId,
        id: &AgentSessionId,
    ) -> Result<Option<SessionView>, StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        let view = self.read_in(&mut work, id).await?;
        work.commit().await?;
        Ok(view)
    }

    async fn read_in(
        &self,
        work: &mut Work,
        id: &AgentSessionId,
    ) -> Result<Option<SessionView>, StoreError> {
        let row = sqlx::query(concat!(
            "SELECT ",
            session_columns!(),
            " FROM session WHERE id = $1::uuid"
        ))
        .bind(id.as_str())
        .fetch_optional(work.connection())
        .await?;
        row.as_ref().map(session).transpose()
    }

    async fn post(
        &self,
        work: &mut Work,
        project: &ProjectId,
        id: &AgentSessionId,
        (message, text): (&str, &str),
    ) -> Result<Posted, StoreError> {
        let state: Option<String> =
            sqlx::query_scalar("SELECT state FROM session WHERE id = $1::uuid FOR UPDATE")
                .bind(id.as_str())
                .fetch_optional(work.connection())
                .await?;
        let Some(state) = state else {
            return Ok(Posted::NoSession);
        };
        let origin = message_origin(message);
        if let Some(seq) = message_seq(work.connection(), id, &origin).await? {
            return Ok(Posted::Kept(seq));
        }
        if state != SessionState::Idle.as_str() {
            return Ok(Posted::Busy);
        }
        let seq = begin_turn(work.connection(), (project, id), (message, text)).await?;
        Ok(Posted::Kept(seq))
    }

    async fn events(
        &self,
        work: &mut Work,
        id: &AgentSessionId,
        page: (i64, u32),
    ) -> Result<Vec<Kept>, StoreError> {
        events_in(work, id, page).await
    }

    async fn recent(
        &self,
        project: &ProjectId,
        limit: u32,
    ) -> Result<Vec<SessionView>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let rows = sqlx::query(concat!(
            "SELECT ",
            session_columns!(),
            " FROM session ORDER BY created_at DESC, id LIMIT $1"
        ))
        .bind(i64::from(limit))
        .fetch_all(&mut *transaction)
        .await?;
        transaction.commit().await?;
        rows.iter().map(session).collect()
    }

    async fn history(
        &self,
        project: &ProjectId,
        id: &AgentSessionId,
    ) -> Result<Vec<Kept>, StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        let events = events_in(&mut work, id, (0, u32::MAX)).await?;
        work.commit().await?;
        Ok(events)
    }

    async fn tool_steps(
        &self,
        project: &ProjectId,
        id: &AgentSessionId,
    ) -> Result<Vec<ToolTrace>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let rows = sqlx::query(TOOL_STEPS)
            .bind(id.as_str())
            .fetch_all(&mut *transaction)
            .await?;
        transaction.commit().await?;
        rows.iter().map(tool_step).collect()
    }
}

/// The most bytes PostgreSQL takes in a `NOTIFY` payload.
const NOTIFY_MAX_BYTES: usize = 7_999;

impl Live for PgAgents {
    /// A piece whose payload, once its text is escaped, is over what `NOTIFY` takes is sent in
    /// halves, in order.
    async fn publish(
        &self,
        held: &Held,
        (step, text): (&ModelStep, &str),
    ) -> Result<(), StoreError> {
        let mut left = vec![text];
        while let Some(text) = left.pop() {
            let payload = json!({
                "project_id": held.project.as_str(),
                "session_id": held.session.as_str(),
                "session_step": step.to_string(),
                "text": text,
            })
            .to_string();
            let mut half = text.len() / 2;
            while !text.is_char_boundary(half) {
                half -= 1;
            }
            if payload.len() > NOTIFY_MAX_BYTES && half > 0 {
                let (first, second) = text.split_at(half);
                left.extend([second, first]);
                continue;
            }
            sqlx::query("SELECT pg_notify($1, $2)")
                .bind(PIECES_CHANNEL)
                .bind(payload)
                .execute(&self.pool)
                .await?;
        }
        Ok(())
    }
}
