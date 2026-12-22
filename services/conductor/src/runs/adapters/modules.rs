//! The ports of runs to the other modules of conductor, through their public interfaces. Governance
//! decides with deploys' newest version, and a call's facts are the record's reading of governance
//! and credentials, so those ports are served by the platform's stores together.

use serde_json::Value;

use crate::database::StoreError;
use crate::governance::{DecideError, Grant, ToolName, approval_of_run, decide, open_approval};
use crate::ids::{ApprovalId, ProjectId, RunId};
use crate::platform::Platform;
use crate::record::{EntryKind, PgRecord, call_facts, record_event, record_refusal};

use super::super::domain::{CallFacts, Outcome, Refusal};
use super::super::ports::{CallChecks, Governor, RunRecorder};

impl Governor for Platform {
    async fn decide(
        &self,
        project: &ProjectId,
        tool: &ToolName,
    ) -> Result<Vec<Grant>, DecideError> {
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

    async fn approval_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<ApprovalId>, StoreError> {
        approval_of_run(&self.governance, project, run).await
    }
}

impl CallChecks for Platform {
    async fn facts(
        &self,
        asked: (&ProjectId, &RunId, &ToolName),
        named: (&str, &str),
    ) -> Result<Option<CallFacts>, StoreError> {
        call_facts((&self.record, self), asked, named).await
    }

    async fn refused(
        &self,
        ids: (&ProjectId, &RunId),
        sequence: u32,
        judged: (&CallFacts, Refusal),
    ) -> Result<(), StoreError> {
        record_refusal(&self.record, ids, sequence, judged).await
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
