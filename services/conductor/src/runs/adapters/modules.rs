//! The ports of runs to the other modules of conductor, through their public interfaces. Governance
//! decides with deploys' newest version, so its port is served by the platform's stores together.

use serde_json::Value;

use crate::database::StoreError;
use crate::governance::{DecideError, Grant, ToolName, decide, open_approval};
use crate::ids::{ApprovalId, ProjectId, RunId};
use crate::platform::Platform;
use crate::record::{EntryKind, PgRecord, record_event};

use super::super::domain::Outcome;
use super::super::ports::{Governor, RunRecorder};

impl Governor for Platform {
    async fn decide(&self, project: &ProjectId, tool: &ToolName) -> Result<Grant, DecideError> {
        decide(&self.governance, &self.deploys, project, tool).await
    }

    async fn open_approval(
        &self,
        project: &ProjectId,
        run: &RunId,
        effect: &Value,
    ) -> Result<ApprovalId, StoreError> {
        open_approval(&self.governance, project, run, effect).await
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
