//! Sessions' turns in conductor's PostgreSQL: a turn queued or abandoned is claimed with `FOR
//! UPDATE SKIP LOCKED` under a new lease, and every write of its holder names that lease, so a
//! holder that lost it changes nothing.

use protocol::Tool;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use sqlx::{PgConnection, Postgres, Row};

use crate::database::{StoreError, in_project, projects_answered, unknown};
use crate::ids::{AgentSessionId, ProjectId};

use super::super::domain::{Event, LEASE_SECONDS, ModelStep, ToolStep};
use super::super::ports::{Held, TurnError, TurnState, TurnStore};
use super::postgres::{PgAgents, insert_event, queued};

/// Whose writes a lease fences: its session's, while it is the lease held.
macro_rules! fenced {
    () => {
        " project_id = $1::uuid AND id = $2::uuid AND lease = $3 AND held "
    };
}

/// The oldest queued or abandoned turn of the project, under a new lease; one taken while still
/// held was abandoned by a replica whose lease ran out.
const CLAIM: &str = "
    UPDATE session AS taken
    SET lease = taken.lease + 1, held = true, lease_until = now() + make_interval(secs => $2),
        abandoned = taken.abandoned + CASE WHEN taken.held THEN 1 ELSE 0 END
    WHERE taken.project_id = $1::uuid AND taken.id = (
        SELECT id FROM session
        WHERE project_id = $1::uuid AND state = 'working' AND lease_until <= now()
        ORDER BY lease_until LIMIT 1 FOR UPDATE SKIP LOCKED)
    RETURNING taken.id::text, taken.lease";

/// How often a claim is tried while a turn is left to take: at read committed, a claim that meets
/// a turn another replica took just then passes over the rest, and takes none.
const CLAIM_TRIES: usize = 3;

const TURN: &str = concat!(
    "SELECT agent, turn, offered::text AS offered, model_step, shown, abandoned,
            GREATEST(extract(epoch FROM now() - turn_began - waited), 0)::bigint AS elapsed
     FROM session WHERE",
    fenced!(),
    "AND state = 'working'"
);

/// A query of `sql` whose first three parameters name `held`.
fn fence<'q>(sql: &'static str, held: &'q Held) -> Query<'q, Postgres, PgArguments> {
    sqlx::query(sql)
        .bind(held.project.as_str())
        .bind(held.session.as_str())
        .bind(held.lease)
}

/// The session's latest sequence, holding its row, while `held` holds its turn.
async fn locked(connection: &mut PgConnection, held: &Held) -> Result<i64, TurnError> {
    let row = fence(
        concat!(
            "SELECT last_seq FROM session WHERE",
            fenced!(),
            "FOR UPDATE"
        ),
        held,
    )
    .fetch_optional(&mut *connection)
    .await
    .map_err(StoreError::from)?;
    let row = row.ok_or(TurnError::Lost)?;
    Ok(row.try_get(0).map_err(StoreError::from)?)
}

async fn kept(
    connection: &mut PgConnection,
    held: &Held,
    origin: &str,
) -> Result<bool, StoreError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM session_event WHERE session_id = $1::uuid AND origin = $2)",
    )
    .bind(held.session.as_str())
    .bind(origin)
    .fetch_one(connection)
    .await?)
}

fn turn_number(turn: u32) -> Result<i32, StoreError> {
    i32::try_from(turn).map_err(|_| unknown(&turn.to_string()))
}

impl PgAgents {
    async fn claim_once(&self, project: &ProjectId) -> Result<Option<Held>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row: Option<(String, i64)> = sqlx::query_as(CLAIM)
            .bind(project.as_str())
            .bind(f64::from(LEASE_SECONDS))
            .fetch_optional(&mut *transaction)
            .await?;
        transaction.commit().await?;
        row.map(|(session, lease)| {
            Ok(Held {
                project: project.clone(),
                session: AgentSessionId::parse(&session).map_err(|error| unknown(&error.0))?,
                lease,
            })
        })
        .transpose()
    }

    /// Whether `project` has a turn queued or abandoned, which a claim may have passed over.
    async fn claimable(&self, project: &ProjectId) -> Result<bool, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let claimable = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM session WHERE state = 'working' AND lease_until <= now())",
        )
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(claimable)
    }

    /// Runs `query`, which writes the turn `held` holds; lost when it changed nothing.
    async fn written(
        &self,
        held: &Held,
        query: Query<'_, Postgres, PgArguments>,
    ) -> Result<(), TurnError> {
        let mut transaction = in_project(&self.pool, &held.project).await?;
        let changed = query
            .execute(&mut *transaction)
            .await
            .map_err(StoreError::from)?
            .rows_affected();
        transaction.commit().await.map_err(StoreError::from)?;
        if changed == 1 {
            Ok(())
        } else {
            Err(TurnError::Lost)
        }
    }

    /// Keeps `event` as the next event of `held`'s session once by `origin`, and, as its last, ends
    /// the turn when `ends`.
    async fn keep(
        &self,
        held: &Held,
        (turn, origin): (u32, &str),
        (event, ends): (&Event, bool),
    ) -> Result<(), TurnError> {
        let mut transaction = in_project(&self.pool, &held.project).await?;
        let seq = locked(&mut transaction, held).await? + 1;
        let turn = turn_number(turn)?;
        keep_once(&mut transaction, held, (turn, origin), (seq, event)).await?;
        if ends {
            sqlx::query(
                "UPDATE session SET state = 'idle', held = false, model_step = NULL
                 WHERE id = $1::uuid",
            )
            .bind(held.session.as_str())
            .execute(&mut *transaction)
            .await
            .map_err(StoreError::from)?;
        }
        transaction.commit().await.map_err(StoreError::from)?;
        Ok(())
    }
}

/// Keeps `event` as the event `seq` of `held`'s session, unless one was kept by `origin`.
async fn keep_once(
    connection: &mut PgConnection,
    held: &Held,
    (turn, origin): (i32, &str),
    (seq, event): (i64, &Event),
) -> Result<(), StoreError> {
    if kept(connection, held, origin).await? {
        return Ok(());
    }
    let ids = (&held.project, &held.session);
    insert_event(connection, ids, (turn, origin), (seq, event)).await?;
    sqlx::query("UPDATE session SET last_seq = $2 WHERE id = $1::uuid")
        .bind(held.session.as_str())
        .bind(seq)
        .execute(connection)
        .await?;
    Ok(())
}

impl TurnStore for PgAgents {
    async fn projects_with_turns(&self) -> Result<Vec<ProjectId>, StoreError> {
        projects_answered(
            &self.pool,
            "SELECT id::text FROM projects_with_turns() AS id ORDER BY 1",
        )
        .await
    }

    async fn claim(&self, project: &ProjectId) -> Result<Option<Held>, StoreError> {
        for _ in 0..CLAIM_TRIES {
            if let Some(held) = self.claim_once(project).await? {
                return Ok(Some(held));
            }
            if !self.claimable(project).await? {
                break;
            }
        }
        Ok(None)
    }

    async fn renew(&self, held: &Held) -> Result<bool, StoreError> {
        let query = fence(
            concat!(
                "UPDATE session SET lease_until = now() + make_interval(secs => $4) WHERE",
                fenced!(),
                "AND state = 'working'"
            ),
            held,
        )
        .bind(f64::from(LEASE_SECONDS));
        match self.written(held, query).await {
            Ok(()) => Ok(true),
            Err(TurnError::Lost) => Ok(false),
            Err(TurnError::Store(error)) => Err(error),
        }
    }

    async fn turn(&self, held: &Held) -> Result<TurnState, TurnError> {
        let mut transaction = in_project(&self.pool, &held.project).await?;
        let row = fence(TURN, held)
            .fetch_optional(&mut *transaction)
            .await
            .map_err(StoreError::from)?;
        transaction.commit().await.map_err(StoreError::from)?;
        let row = row.ok_or(TurnError::Lost)?;
        Ok(turn_state(&row)?)
    }

    async fn offer(&self, held: &Held, tools: &[Tool]) -> Result<(), TurnError> {
        let offered = serde_json::to_string(tools).map_err(|error| unknown(&error.to_string()))?;
        let sql = concat!("UPDATE session SET offered = $4::jsonb WHERE", fenced!());
        self.written(held, fence(sql, held).bind(offered)).await
    }

    async fn append(
        &self,
        held: &Held,
        (turn, origin): (u32, &str),
        event: &Event,
    ) -> Result<(), TurnError> {
        self.keep(held, (turn, origin), (event, false)).await
    }

    async fn ask_as(&self, held: &Held, step: &ModelStep) -> Result<(), TurnError> {
        let sql = concat!(
            "UPDATE session SET model_step = $4, shown = false WHERE",
            fenced!()
        );
        self.written(held, fence(sql, held).bind(step.to_string()))
            .await
    }

    async fn shown(&self, held: &Held) -> Result<(), TurnError> {
        let sql = concat!("UPDATE session SET shown = true WHERE", fenced!());
        self.written(held, fence(sql, held)).await
    }

    async fn release(&self, held: &Held, step: &ToolStep) -> Result<bool, TurnError> {
        let sql = concat!(
            "UPDATE session SET state = 'waiting', held = false, abandoned = 0,
                 released_at = now()
             WHERE",
            fenced!(),
            "AND state = 'working' AND run_ended IS DISTINCT FROM $4"
        );
        match self
            .written(held, fence(sql, held).bind(step.to_string()))
            .await
        {
            Ok(()) => Ok(true),
            Err(TurnError::Lost) => {
                let mut transaction = in_project(&self.pool, &held.project).await?;
                locked(&mut transaction, held).await?;
                Ok(false)
            }
            Err(error) => Err(error),
        }
    }

    async fn await_outcome(&self, held: &Held, seconds: u32) -> Result<(), TurnError> {
        let sql = concat!(
            "UPDATE session SET held = false, abandoned = 0,
                 lease_until = now() + make_interval(secs => $4)
             WHERE",
            fenced!()
        );
        self.written(held, fence(sql, held).bind(f64::from(seconds)))
            .await
    }

    async fn queue_again(&self, held: &Held) -> Result<(), StoreError> {
        let sql = "UPDATE session SET lease_until = '-infinity'
             WHERE project_id = $1::uuid AND id = $2::uuid AND lease = $3 AND NOT held
               AND state = 'working'";
        let mut transaction = in_project(&self.pool, &held.project).await?;
        if fence(sql, held)
            .execute(&mut *transaction)
            .await?
            .rows_affected()
            > 0
        {
            queued(&mut transaction).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    async fn end(&self, held: &Held, turn: u32, event: &Event) -> Result<(), TurnError> {
        let origin = super::super::domain::end_origin(turn);
        self.keep(held, (turn, &origin), (event, true)).await
    }
}

fn turn_state(row: &sqlx::postgres::PgRow) -> Result<TurnState, StoreError> {
    let offered: Option<String> = row.try_get("offered")?;
    let offered = offered
        .map(|text| serde_json::from_str(&text).map_err(|error| unknown(&error.to_string())))
        .transpose()?;
    let number = |column: &str| -> Result<u32, StoreError> {
        let value: i32 = row.try_get(column)?;
        u32::try_from(value).map_err(|_| unknown(&value.to_string()))
    };
    let elapsed: i64 = row.try_get("elapsed")?;
    Ok(TurnState {
        agent: row.try_get("agent")?,
        turn: number("turn")?,
        offered,
        model_step: row.try_get("model_step")?,
        shown: row.try_get("shown")?,
        abandoned: number("abandoned")?,
        elapsed_seconds: u64::try_from(elapsed).unwrap_or_default(),
    })
}
