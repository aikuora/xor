//! The ports of runs to the other modules of conductor, through their public interfaces.

use serde_json::Value;

use crate::database::StoreError;
use crate::governance::{DecideError, Grant, PgGovernance, ToolName, decide, open_approval};
use crate::ids::{ApprovalId, ProjectId, RunId};
use crate::record::{EntryKind, PgRecord, record_event};

use super::super::domain::Outcome;
use super::super::ports::{Governor, RunRecorder};

impl Governor for PgGovernance {
    async fn decide(&self, project: &ProjectId, tool: &ToolName) -> Result<Grant, DecideError> {
        decide(self, project, tool).await
    }

    async fn open_approval(
        &self,
        project: &ProjectId,
        run: &RunId,
        effect: &Value,
    ) -> Result<ApprovalId, StoreError> {
        open_approval(self, project, run, effect).await
    }
}

impl RunRecorder for PgRecord {
    async fn record_finished(
        &self,
        project: &ProjectId,
        run: &RunId,
        outcome: Outcome,
    ) -> Result<(), StoreError> {
        let outcome = match outcome {
            Outcome::Succeeded => "succeeded",
            Outcome::Failed => "failed",
        };
        record_event(self, project, run, EntryKind::RunFinished, Some(outcome)).await
    }
}
