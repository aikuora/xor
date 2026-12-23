//! A connector call's outcome, as `egress` reports it once the external system answered or the
//! call's time ran out: saved once as its step's answer, in the transaction that marks the step, so
//! a replay of its run gets that answer back and nothing leaves again.

use protocol::{Answer, ConnectorCallOutcome};

use crate::database::{StoreError, Work, unknown};
use crate::ids::{ProjectId, StepId};
use crate::runs::StepState;

use super::super::domain::EntryKind;
use super::super::ports::{NewEntry, RecordStore, RunCheck};
use super::{OutcomeError, entry};

/// The entry kind of `outcome`, the state it moves its step to, and its content: the answer.
fn ended(
    outcome: &ConnectorCallOutcome,
) -> Result<(EntryKind, StepState, Option<String>), StoreError> {
    match outcome {
        ConnectorCallOutcome::Answered(answer) => {
            let content =
                serde_json::to_string(answer).map_err(|error| unknown(&error.to_string()))?;
            Ok((EntryKind::CallAnswered, StepState::Answered, Some(content)))
        }
        ConnectorCallOutcome::Uncertain {} => {
            Ok((EntryKind::CallUncertain, StepState::Uncertain, None))
        }
    }
}

/// Records the outcome of the connector call recorded as the entry `entry`, once: its answer, with
/// the credential struck, as its step's, or that it is uncertain, which a replay never sends again.
/// The step is marked in the same transaction. The outcome's entry.
pub async fn record_call_outcome(
    (store, runs): (&impl RecordStore, &impl RunCheck),
    project: &ProjectId,
    (call, outcome): (i64, &ConnectorCallOutcome),
) -> Result<i64, OutcomeError> {
    let mut work = store.begin(project).await?;
    let (run, step, sequence) = store
        .external_call(&mut work, call)
        .await?
        .ok_or(OutcomeError::NotFound)?;
    let (kind, to, content) = ended(outcome)?;
    let ended = NewEntry {
        run: Some(&run),
        step: Some(&step),
        sequence: Some(sequence),
        outcome: Some(to.as_str()),
        content: content.as_deref(),
        ..entry(kind)
    };
    if !runs.mark(&mut work, &step, (StepState::Sent, to)).await? {
        return Err(OutcomeError::Recorded);
    }
    let id = store
        .append_once(&mut work, project, ended)
        .await?
        .ok_or(OutcomeError::Recorded)?;
    work.commit().await?;
    Ok(id)
}

/// The answer the record saved for `step`, read as part of `work`.
pub async fn step_answer(
    store: &impl RecordStore,
    work: &mut Work,
    step: &StepId,
) -> Result<Option<Answer>, StoreError> {
    store
        .step_answer(work, step)
        .await?
        .map(|content| {
            serde_json::from_str::<Answer>(&content).map_err(|error| unknown(&error.to_string()))
        })
        .transpose()
}
