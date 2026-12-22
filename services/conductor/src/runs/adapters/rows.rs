//! What a run's queries give back, read as the domain's values; a value a constraint keeps well
//! formed that is not is an unknown error.

use serde_json::Value;
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::database::StoreError;
use crate::governance::ToolName;
use crate::ids::{AgentSessionId, PersonId, VersionId};

use super::super::domain::{Ended, Work as RunWork};
use super::postgres::{run_id, unknown};

pub(super) fn tool(row: &PgRow) -> Result<ToolName, StoreError> {
    let tool: String = row.try_get("tool")?;
    ToolName::parse(&tool).ok_or_else(|| unknown(&tool))
}

pub(super) fn person(row: &PgRow) -> Result<Option<PersonId>, StoreError> {
    person_id(row.try_get("person_id")?)
}

pub(super) fn handed_out(row: &PgRow) -> Result<RunWork, StoreError> {
    let run: String = row.try_get("id")?;
    let input: String = row.try_get("input")?;
    let version: Option<String> = row.try_get("version_id")?;
    Ok(RunWork {
        run: run_id(&run)?,
        tool: tool(row)?,
        input: serde_json::from_str::<Value>(&input)
            .map_err(|error| unknown(&error.to_string()))?,
        version: version
            .map(|version| VersionId::parse(&version).map_err(|error| unknown(&error.0)))
            .transpose()?,
    })
}

/// The session step that started a run, if one did.
pub(super) fn session(
    session: Option<String>,
    step: Option<String>,
) -> Result<Option<(AgentSessionId, String)>, StoreError> {
    match (session, step) {
        (Some(session), Some(step)) => Ok(Some((
            AgentSessionId::parse(&session).map_err(|error| unknown(&error.0))?,
            step,
        ))),
        _ => Ok(None),
    }
}

/// What `RETURNING id::text, session_id::text, session_step, person_id::text` gives of a run.
pub(super) type EndedRow = (String, Option<String>, Option<String>, Option<String>);

/// A run that just ended, as `EndedRow` gives it.
pub(super) fn ended((run, started, step, person): EndedRow) -> Result<Ended, StoreError> {
    Ok(Ended {
        run: run_id(&run)?,
        session: session(started, step)?,
        person: person_id(person)?,
    })
}

fn person_id(person: Option<String>) -> Result<Option<PersonId>, StoreError> {
    person
        .map(|person| PersonId::parse(&person).map_err(|error| unknown(&error.0)))
        .transpose()
}
