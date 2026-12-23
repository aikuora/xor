//! A run's steps in conductor's PostgreSQL, each read and written as part of the work it belongs
//! to, which row-level security confines to its project.

use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::database::{StoreError, Work, unknown};
use crate::governance::endpoint_of;
use crate::ids::{ApprovalId, ProjectId, RunId, StepId};

use super::super::domain::{Step, StepDecision, StepState, Steps};
use super::super::ports::NewStep;

/// A query of steps, with every column a step is read with, and `$where` choosing which.
macro_rules! select_steps {
    ($where:literal) => {
        concat!(
            "SELECT id::text AS id, sequence, connector, endpoint, method, path, facts, decision,
                    state, approval_id::text AS approval_id
             FROM step WHERE ",
            $where
        )
    };
}

fn step(row: &PgRow) -> Result<Step, StoreError> {
    let id: String = row.try_get("id")?;
    let sequence: i32 = row.try_get("sequence")?;
    let (decision, state, approval) = standing(row)?;
    Ok(Step {
        id: StepId::parse(&id).map_err(|error| unknown(&error.0))?,
        sequence: u32::try_from(sequence).map_err(|_| unknown(&sequence.to_string()))?,
        endpoint: endpoint_of(row)?,
        facts: row.try_get("facts")?,
        decision,
        state,
        approval,
    })
}

/// How a step was decided, where it stands, and the approval it waits on.
fn standing(row: &PgRow) -> Result<(StepDecision, StepState, Option<ApprovalId>), StoreError> {
    let decision: String = row.try_get("decision")?;
    let state: String = row.try_get("state")?;
    let approval: Option<String> = row.try_get("approval_id")?;
    let approval = approval
        .map(|approval| ApprovalId::parse(&approval).map_err(|error| unknown(&error.0)))
        .transpose()?;
    Ok((
        StepDecision::parse(&decision).ok_or_else(|| unknown(&decision))?,
        StepState::parse(&state).ok_or_else(|| unknown(&state))?,
        approval,
    ))
}

fn sequence(sequence: u32) -> i32 {
    i32::try_from(sequence).unwrap_or(i32::MAX)
}

/// The step of `run` at `sequence`, how many steps the run has, and whether one waits or was not
/// approved.
pub async fn at(work: &mut Work, run: &RunId, at: u32) -> Result<Steps, StoreError> {
    let saved = sqlx::query(select_steps!("run_id = $1::uuid AND sequence = $2"))
        .bind(run.as_str())
        .bind(sequence(at))
        .fetch_optional(work.connection())
        .await?;
    let (count, waits): (i64, bool) = sqlx::query_as(
        "SELECT count(*),
                count(*) FILTER (WHERE state IN ('waiting', 'rejected', 'expired')) > 0
         FROM step WHERE run_id = $1::uuid",
    )
    .bind(run.as_str())
    .fetch_one(work.connection())
    .await?;
    Ok(Steps {
        saved: saved.as_ref().map(step).transpose()?,
        count: u32::try_from(count).unwrap_or(u32::MAX),
        waits,
    })
}

/// The step `id` of `run`.
pub async fn by_id(work: &mut Work, run: &RunId, id: &StepId) -> Result<Option<Step>, StoreError> {
    let row = sqlx::query(select_steps!("run_id = $1::uuid AND id = $2::uuid"))
        .bind(run.as_str())
        .bind(id.as_str())
        .fetch_optional(work.connection())
        .await?;
    row.as_ref().map(step).transpose()
}

/// The step of `run` made to wait for its approval that was not sent yet: still waiting, approved,
/// or not approved. The newest is the one the attempt ended at: an approved step whose call failed
/// before it was sent stays approved while the run goes on to a later write.
pub async fn waited_on(work: &mut Work, run: &RunId) -> Result<Option<Step>, StoreError> {
    let row = sqlx::query(select_steps!(
        "run_id = $1::uuid AND decision = 'wait'
         AND state IN ('waiting', 'allowed', 'rejected', 'expired')
         ORDER BY sequence DESC LIMIT 1"
    ))
    .bind(run.as_str())
    .fetch_optional(work.connection())
    .await?;
    row.as_ref().map(step).transpose()
}

/// Saves `new` as its run's step, where its decision starts it.
pub async fn save(
    work: &mut Work,
    project: &ProjectId,
    new: NewStep<'_>,
) -> Result<StepId, StoreError> {
    let id: String = sqlx::query_scalar(
        "INSERT INTO step
             (project_id, run_id, sequence, connector, endpoint, method, path, facts, decision,
              state)
         VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id::text",
    )
    .bind(project.as_str())
    .bind(new.run.as_str())
    .bind(sequence(new.sequence))
    .bind(&new.endpoint.connector)
    .bind(&new.endpoint.name)
    .bind(new.endpoint.method.as_str())
    .bind(&new.endpoint.path)
    .bind(new.facts)
    .bind(new.decision.as_str())
    .bind(new.decision.first().as_str())
    .fetch_one(work.connection())
    .await?;
    StepId::parse(&id).map_err(|error| unknown(&error.0))
}

/// Notes the approval `step` waits for.
pub async fn wait_for(
    work: &mut Work,
    step: &StepId,
    approval: &ApprovalId,
) -> Result<(), StoreError> {
    sqlx::query("UPDATE step SET approval_id = $2::uuid WHERE id = $1::uuid")
        .bind(step.as_str())
        .bind(approval.as_str())
        .execute(work.connection())
        .await?;
    Ok(())
}

/// Moves `step` from one state to another; false when it was not in the first.
pub async fn move_to(
    work: &mut Work,
    step: &StepId,
    (from, to): (StepState, StepState),
) -> Result<bool, StoreError> {
    let moved = sqlx::query("UPDATE step SET state = $3 WHERE id = $1::uuid AND state = $2")
        .bind(step.as_str())
        .bind(from.as_str())
        .bind(to.as_str())
        .execute(work.connection())
        .await?
        .rows_affected();
    Ok(moved == 1)
}
