//! Runs in conductor's PostgreSQL, each query confined to its project; their steps are in `steps`.

use sqlx::postgres::PgRow;
use sqlx::{PgConnection, PgPool, Row};

use crate::database::{StoreError, Work};
use crate::governance::ToolName;
use crate::ids::{AgentSessionId, ApprovalId, PersonId, ProjectId, RunId, StepId, VersionId};

use super::super::domain::{
    Ended, Held, RunCall, RunState, SessionRun, Step, StepState, Steps, ToolCallView,
    Work as RunWork,
};
use super::super::ports::{Finish, NewRun, NewStep, RunStore};
use super::rows::{EndedRow, ended, handed_out, person, session, tool};
use super::{sessions, steps};

#[derive(Clone)]
pub struct PgRuns {
    pool: PgPool,
}

impl PgRuns {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// The tool of each of `runs`, and the declared name of the endpoint each of `steps` calls, read in
/// the caller's transaction confined to their project, each as `(id, name)`.
pub async fn names_of(
    connection: &mut PgConnection,
    (runs, steps): (&[String], &[String]),
) -> Result<(Vec<(String, String)>, Vec<(String, String)>), StoreError> {
    let tools = sqlx::query_as("SELECT id::text, tool FROM run WHERE id = ANY($1::uuid[])")
        .bind(runs)
        .fetch_all(&mut *connection)
        .await?;
    let endpoints =
        sqlx::query_as("SELECT id::text, endpoint FROM step WHERE id = ANY($1::uuid[])")
            .bind(steps)
            .fetch_all(connection)
            .await?;
    Ok((tools, endpoints))
}

pub(super) fn unknown(what: &str) -> StoreError {
    StoreError::Unknown(what.chars().take(64).collect())
}

pub(super) fn run_id(text: &str) -> Result<RunId, StoreError> {
    RunId::parse(text).map_err(|error| unknown(&error.0))
}

impl PgRuns {
    /// The row of `run`, with every column a run is read with, if it exists.
    async fn row(&self, project: &ProjectId, run: &RunId) -> Result<Option<PgRow>, StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        let row = Self::row_in(&mut work, project, run).await?;
        work.commit().await?;
        Ok(row)
    }

    /// The row of `run`, as part of `work`.
    async fn row_in(
        work: &mut Work,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<PgRow>, StoreError> {
        let row = sqlx::query(
            "SELECT person_id::text AS person_id, tool, state, output,
                    (SELECT approval_id::text FROM step
                     WHERE step.project_id = run.project_id AND step.run_id = run.id
                       AND step.state = 'waiting'
                     ORDER BY sequence LIMIT 1) AS approval_id
             FROM run WHERE project_id = $1::uuid AND id = $2::uuid",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .fetch_optional(work.connection())
        .await?;
        Ok(row)
    }
}

pub(super) fn state(row: &PgRow) -> Result<RunState, StoreError> {
    let state: String = row.try_get("state")?;
    RunState::parse(&state).ok_or_else(|| unknown(&state))
}

impl RunStore for PgRuns {
    async fn begin(&self, project: &ProjectId) -> Result<Work, StoreError> {
        Work::begin(&self.pool, project).await
    }

    async fn create(
        &self,
        work: &mut Work,
        project: &ProjectId,
        run: NewRun<'_>,
    ) -> Result<RunId, StoreError> {
        let (session, step) = run.session.unzip();
        let id: String = sqlx::query_scalar(
            "INSERT INTO run
                 (project_id, tool, input, state, session_id, session_step, version_id, person_id)
             VALUES ($1::uuid, $2, $3::jsonb, 'queued', $4::uuid, $5, $6::uuid, $7::uuid)
             RETURNING id::text",
        )
        .bind(project.as_str())
        .bind(run.tool.as_str())
        .bind(run.input.to_string())
        .bind(session.map(AgentSessionId::as_str))
        .bind(step)
        .bind(run.version.map(VersionId::as_str))
        .bind(run.person.as_str())
        .fetch_one(work.connection())
        .await?;
        run_id(&id)
    }

    async fn claim(
        &self,
        work: &mut Work,
        project: &ProjectId,
    ) -> Result<Option<(RunWork, Option<PersonId>)>, StoreError> {
        let row = sqlx::query(
            "UPDATE run SET state = 'running'
             WHERE (project_id, id) = (
                 SELECT project_id, id FROM run
                 WHERE project_id = $1::uuid AND state = 'queued'
                 ORDER BY created_at LIMIT 1 FOR UPDATE SKIP LOCKED)
             RETURNING id::text AS id, tool, input::text AS input, version_id::text AS version_id,
                       person_id::text AS person_id",
        )
        .bind(project.as_str())
        .fetch_optional(work.connection())
        .await?;
        row.map(|row| Ok((handed_out(&row)?, person(&row)?)))
            .transpose()
    }

    async fn hold_running(&self, work: &mut Work, run: &RunId) -> Result<Option<Held>, StoreError> {
        let row = sqlx::query(
            "SELECT tool, person_id::text AS person_id, session_id::text AS session_id,
                    session_step
             FROM run WHERE id = $1::uuid AND state = 'running' FOR UPDATE",
        )
        .bind(run.as_str())
        .fetch_optional(work.connection())
        .await?;
        row.map(|row| {
            Ok(Held {
                tool: tool(&row)?,
                person: person(&row)?,
                session: session(row.try_get("session_id")?, row.try_get("session_step")?)?,
            })
        })
        .transpose()
    }

    async fn person_in(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> Result<Option<PersonId>, StoreError> {
        let row = sqlx::query("SELECT person_id::text AS person_id FROM run WHERE id = $1::uuid")
            .bind(run.as_str())
            .fetch_optional(work.connection())
            .await?;
        Ok(row.as_ref().map(person).transpose()?.flatten())
    }

    async fn hold(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> Result<Option<(RunState, Option<PersonId>)>, StoreError> {
        let row = sqlx::query(
            "SELECT state, person_id::text AS person_id FROM run WHERE id = $1::uuid FOR UPDATE",
        )
        .bind(run.as_str())
        .fetch_optional(work.connection())
        .await?;
        row.map(|row| Ok((state(&row)?, person(&row)?))).transpose()
    }

    async fn transition(
        &self,
        work: &mut Work,
        run: &RunId,
        (from, to): (RunState, RunState),
        run_micros: u64,
    ) -> Result<bool, StoreError> {
        let changed = sqlx::query(
            "UPDATE run SET state = $3, run_micros = run_micros + $4
             WHERE id = $1::uuid AND state = $2",
        )
        .bind(run.as_str())
        .bind(from.as_str())
        .bind(to.as_str())
        .bind(i64::try_from(run_micros).unwrap_or(i64::MAX))
        .execute(work.connection())
        .await?
        .rows_affected();
        Ok(changed == 1)
    }

    async fn end(
        &self,
        work: &mut Work,
        (project, run): (&ProjectId, &RunId),
        (from, to): (RunState, RunState),
        (output, run_micros): (&str, u64),
    ) -> Result<Option<Ended>, StoreError> {
        let row: Option<EndedRow> = sqlx::query_as(
            "UPDATE run SET state = $4, output = $5, run_micros = run_micros + $6
             WHERE project_id = $1::uuid AND id = $2::uuid AND state = $3
             RETURNING id::text, session_id::text, session_step, person_id::text",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .bind(from.as_str())
        .bind(to.as_str())
        .bind(output)
        .bind(i64::try_from(run_micros).unwrap_or(i64::MAX))
        .fetch_optional(work.connection())
        .await?;
        row.map(ended).transpose()
    }

    async fn finish(
        &self,
        work: &mut Work,
        (project, run): (&ProjectId, &RunId),
        finish: Finish<'_>,
    ) -> Result<Option<Ended>, StoreError> {
        let startup = i64::try_from(finish.startup_micros).unwrap_or(i64::MAX);
        let row: Option<EndedRow> = sqlx::query_as(
            "UPDATE run SET state = $3, output = $4, startup_micros = $5,
                 run_micros = run_micros + $6
             WHERE project_id = $1::uuid AND id = $2::uuid AND state = 'running'
             RETURNING id::text, session_id::text, session_step, person_id::text",
        )
        .bind(project.as_str())
        .bind(run.as_str())
        .bind(finish.outcome.state().as_str())
        .bind(finish.output)
        .bind(startup)
        .bind(i64::try_from(finish.run_micros).unwrap_or(i64::MAX))
        .fetch_optional(work.connection())
        .await?;
        row.map(ended).transpose()
    }

    async fn step_at(
        &self,
        work: &mut Work,
        run: &RunId,
        sequence: u32,
    ) -> Result<Steps, StoreError> {
        steps::at(work, run, sequence).await
    }

    async fn step(
        &self,
        work: &mut Work,
        run: &RunId,
        step: &StepId,
    ) -> Result<Option<Step>, StoreError> {
        steps::by_id(work, run, step).await
    }

    async fn waited_on(&self, work: &mut Work, run: &RunId) -> Result<Option<Step>, StoreError> {
        steps::waited_on(work, run).await
    }

    async fn save_step(
        &self,
        work: &mut Work,
        project: &ProjectId,
        step: NewStep<'_>,
    ) -> Result<StepId, StoreError> {
        steps::save(work, project, step).await
    }

    async fn wait_for(
        &self,
        work: &mut Work,
        step: &StepId,
        approval: &ApprovalId,
    ) -> Result<(), StoreError> {
        steps::wait_for(work, step, approval).await
    }

    async fn move_step(
        &self,
        work: &mut Work,
        step: &StepId,
        moved: (StepState, StepState),
    ) -> Result<bool, StoreError> {
        steps::move_to(work, step, moved).await
    }

    async fn read(
        &self,
        work: &mut Work,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<ToolCallView>, StoreError> {
        let Some(row) = Self::row_in(work, project, run).await? else {
            return Ok(None);
        };
        let state = state(&row)?;
        let approval: Option<String> = row.try_get("approval_id")?;
        Ok(Some(ToolCallView {
            person: person(&row)?,
            tool: row.try_get("tool")?,
            state,
            output: row.try_get("output")?,
            approval: approval
                .filter(|_| state == RunState::Waiting)
                .map(|approval| ApprovalId::parse(&approval).map_err(|error| unknown(&error.0)))
                .transpose()?,
        }))
    }

    async fn of_session_step(
        &self,
        project: &ProjectId,
        (session, step): (&AgentSessionId, &str),
    ) -> Result<Option<SessionRun>, StoreError> {
        let runs = sessions::runs_of(&self.pool, project, (session, Some(step))).await?;
        Ok(runs.into_iter().next())
    }

    async fn of_session(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> Result<Vec<SessionRun>, StoreError> {
        sessions::runs_of(&self.pool, project, (session, None)).await
    }

    async fn running_tool(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<ToolName>, StoreError> {
        let Some(row) = self.row(project, run).await? else {
            return Ok(None);
        };
        if state(&row)? == RunState::Running {
            tool(&row).map(Some)
        } else {
            Ok(None)
        }
    }

    async fn call_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<RunCall>, StoreError> {
        let Some(row) = self.row(project, run).await? else {
            return Ok(None);
        };
        Ok(Some(RunCall {
            tool: tool(&row)?,
            ended: state(&row)?.ended(),
        }))
    }

    async fn fail_unstarted(
        &self,
        work: &mut Work,
        (project, tools): (&ProjectId, &[ToolName]),
        reason: &str,
    ) -> Result<Vec<Ended>, StoreError> {
        let tools: Vec<&str> = tools.iter().map(ToolName::as_str).collect();
        let rows: Vec<EndedRow> = sqlx::query_as(
            "UPDATE run SET state = 'failed', output = $2
             WHERE project_id = $1::uuid AND state IN ('waiting', 'queued') AND tool = ANY($3)
             RETURNING id::text, session_id::text, session_step, person_id::text",
        )
        .bind(project.as_str())
        .bind(reason)
        .bind(tools)
        .fetch_all(work.connection())
        .await?;
        rows.into_iter().map(ended).collect()
    }
}
