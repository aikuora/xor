//! An approval's row as conductor's PostgreSQL keeps it, read back as the domain's approval.

use crate::database::StoreError;
use crate::ids::{NotAnId, PersonId, RunId, StepId};

use super::super::domain::{AnsweredBy, Approval, ApprovalState};
use super::postgres::unknown;

/// An approval's row: its run, step, person, state, whether its lifetime passed, and who answered
/// with which version and node.
pub(super) type ApprovalRow = (
    String,
    Option<String>,
    Option<String>,
    String,
    Option<bool>,
    Option<String>,
    Option<i32>,
    Option<String>,
);

/// An id as kept, which a constraint makes well formed.
fn kept_id<T>(parsed: Result<T, NotAnId>) -> Result<T, StoreError> {
    parsed.map_err(|error| unknown(&error.0))
}

pub(super) fn approval_of(
    (run, step, person, state, past, by, version, node): ApprovalRow,
) -> Result<Approval, StoreError> {
    Ok(Approval {
        run: kept_id(RunId::parse(&run))?,
        step: step.map(|step| kept_id(StepId::parse(&step))).transpose()?,
        person: person
            .map(|person| kept_id(PersonId::parse(&person)))
            .transpose()?,
        state: ApprovalState::parse(&state).ok_or_else(|| unknown(&state))?,
        past: past.unwrap_or(false),
        answered: answered_by((by, version, node))?,
    })
}

/// Who answered an approval with which version and node, when it was answered.
fn answered_by(
    (by, version, node): (Option<String>, Option<i32>, Option<String>),
) -> Result<Option<AnsweredBy>, StoreError> {
    let (Some(person), Some(version), Some(node)) = (by, version, node) else {
        return Ok(None);
    };
    Ok(Some(AnsweredBy {
        person: kept_id(PersonId::parse(&person))?,
        version: u32::try_from(version).map_err(|_| unknown(&version.to_string()))?,
        node,
    }))
}
