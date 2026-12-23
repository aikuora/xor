//! The ports of runs to the other modules of conductor, through their public interfaces. Governance
//! decides with deploys' newest version and shows an approval's tree with it and trees, a version's
//! component is deploys', a call's facts are the record's reading of governance and credentials,
//! beside the answers the record saved for a run's steps, and a run's start and attempts are
//! recorded with what metering counts of them, so those ports are served by the platform's stores
//! together.

use crate::database::{StoreError, Work};
use crate::deploys::{PgDeploys, kept_component};
use crate::governance::{
    DecideError, Decided, Opened, Opening, ToolName, cancel_approvals, decide, open_approval,
    record_opened,
};
use crate::identity::{ActingError, Caller};
use crate::ids::{PersonId, ProjectId, RunId, StepId, VersionId};
use crate::platform::Platform;
use crate::record::{
    EntryKind, Refused, call_facts, record_attempt, record_call_refused, record_caller_refused,
    record_refusal, record_refused, record_started, step_answer,
};

use super::super::domain::{CallFacts, Refusal, RunState};
use super::super::ports::{Acting, CallChecks, Components, Governor, RunRecorder};

impl Governor for Platform {
    async fn decide(&self, project: &ProjectId, tool: &ToolName) -> Result<Decided, DecideError> {
        decide(&self.governance, &self.deploys, project, tool).await
    }

    async fn open_approval(
        &self,
        work: &mut Work,
        project: &ProjectId,
        opening: Opening<'_>,
    ) -> Result<Opened, StoreError> {
        let stores = (&self.governance, &self.deploys, &self.trees);
        open_approval(stores, work, project, (opening, self.approvals)).await
    }

    async fn record_opened(
        &self,
        work: &mut Work,
        project: &ProjectId,
        opened: (&RunId, &StepId, Option<&PersonId>),
    ) -> Result<(), StoreError> {
        record_opened(self, work, project, opened).await
    }

    async fn cancel_approvals(&self, work: &mut Work, runs: &[RunId]) -> Result<(), StoreError> {
        cancel_approvals(&self.governance, work, runs).await
    }
}

impl Components for PgDeploys {
    async fn component_sha256(
        &self,
        work: &mut Work,
        version: &VersionId,
    ) -> Result<Option<String>, StoreError> {
        kept_component(self, work, version).await
    }
}

impl CallChecks for Platform {
    async fn facts(
        &self,
        asked: (&ProjectId, &RunId, &ToolName),
        named: (&str, &str),
    ) -> Result<Option<CallFacts>, StoreError> {
        let (project, _, tool) = asked;
        call_facts((&self.record, self), (project, tool), named).await
    }

    async fn refused(
        &self,
        ids: (&ProjectId, &RunId),
        sequence: u32,
        judged: (&CallFacts, Refusal),
    ) -> Result<(), StoreError> {
        record_refusal((&self.record, &self.runs), ids, sequence, judged).await
    }

    async fn refused_call(
        &self,
        ids: (&ProjectId, &RunId),
        reason: &str,
    ) -> Result<(), StoreError> {
        record_call_refused((&self.record, &self.runs), ids, reason).await
    }

    async fn answer(
        &self,
        work: &mut Work,
        step: &StepId,
    ) -> Result<Option<protocol::Answer>, StoreError> {
        step_answer(&self.record, work, step).await
    }
}

impl RunRecorder for Platform {
    async fn record_started(
        &self,
        work: &mut Work,
        project: &ProjectId,
        started: Acting<'_>,
    ) -> Result<(), StoreError> {
        let ports = (&self.record, &self.metering);
        record_started(ports, work, project, started).await
    }

    async fn record_attempt(
        &self,
        work: &mut Work,
        project: &ProjectId,
        attempt: Acting<'_>,
        ended: (RunState, u64),
    ) -> Result<(), StoreError> {
        let ports = (&self.record, &self.metering);
        record_attempt(ports, work, project, attempt, ended).await
    }

    async fn record_refused(
        &self,
        project: &ProjectId,
        person: &PersonId,
        reason: &str,
    ) -> Result<(), StoreError> {
        let refused = Refused {
            kind: EntryKind::ToolCallRefused,
            person,
            reason,
            run: None,
            version: None,
        };
        record_refused(&self.record, project, refused).await
    }

    async fn record_caller_refused(
        &self,
        caller: &impl Caller,
        reason: &str,
    ) -> Result<(), ActingError> {
        let refused = (EntryKind::ToolCallRefused, reason);
        record_caller_refused(&self.record, caller, refused).await
    }
}
