//! The record's ports to runs, governance, credentials, deploys and metering, through their public
//! interfaces. Whether a Grant applies depends on deploys' newest version too, so that port is
//! served by the platform's stores together.

use protocol::{ModelProvider, Usage};

use crate::credentials::{model_key_standing, standing as credential_standing};
use crate::database::{StoreError, Work};
use crate::deploys::{PgDeploys, newest_agent};
use crate::governance::{ApprovalState, Called, Standing, ToolName, approval_answer, called};
use crate::ids::{ApprovalId, PersonId, ProjectId, RunId, StepId};
use crate::metering::{Execution, PgMetering, meter_compute, meter_execution, meter_model_tokens};
use crate::platform::Platform;
use crate::runs::{
    PgRuns, RunCall, Step, StepState, call_of, mark_step, person_in, person_of, running_tool,
    step_of,
};

use super::super::ports::{Agents, Allowance, Meter, Metered, RunCheck};

impl RunCheck for PgRuns {
    async fn running_tool(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<ToolName>, StoreError> {
        running_tool(self, project, run).await
    }

    async fn call_of(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<RunCall>, StoreError> {
        call_of(self, project, run).await
    }

    async fn person(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<PersonId>, StoreError> {
        person_of(self, project, run).await
    }

    async fn person_in(
        &self,
        work: &mut Work,
        run: &RunId,
    ) -> Result<Option<PersonId>, StoreError> {
        person_in(self, work, run).await
    }

    async fn step(
        &self,
        work: &mut Work,
        (run, step): (&RunId, &StepId),
    ) -> Result<Option<Step>, StoreError> {
        step_of(self, work, run, step).await
    }

    async fn mark(
        &self,
        work: &mut Work,
        step: &StepId,
        moved: (StepState, StepState),
    ) -> Result<bool, StoreError> {
        mark_step(self, work, step, moved).await
    }
}

impl Allowance for Platform {
    async fn called(
        &self,
        work: &mut Work,
        tool: &ToolName,
        named: (&str, &str),
    ) -> Result<Option<Called>, StoreError> {
        let stores = (&self.governance, &self.deploys);
        called(stores, work, tool, named).await
    }

    async fn credential(&self, work: &mut Work, connector: &str) -> Result<Standing, StoreError> {
        credential_standing(&self.credentials, work, connector).await
    }

    async fn model_key(
        &self,
        work: &mut Work,
        provider: &ModelProvider,
    ) -> Result<Standing, StoreError> {
        model_key_standing(&self.credentials, work, provider).await
    }

    async fn approved(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
    ) -> Result<Option<(PersonId, u32, String)>, StoreError> {
        let kept = approval_answer(&self.governance, work, approval).await?;
        Ok(kept
            .filter(|kept| kept.state == ApprovalState::Approved)
            .and_then(|kept| kept.answered)
            .map(|answered| (answered.person, answered.version, answered.node)))
    }
}

impl Agents for PgDeploys {
    async fn newest(
        &self,
        project: &ProjectId,
        name: &str,
    ) -> Result<Option<(ModelProvider, String)>, StoreError> {
        Ok(newest_agent(self, project, name).await?.map(|newest| {
            let provider = ModelProvider {
                name: newest.provider.name,
                kind: newest.provider.kind,
            };
            (provider, newest.model.id)
        }))
    }
}

impl Meter for PgMetering {
    async fn model_tokens(
        &self,
        work: &mut Work,
        project: &ProjectId,
        metered: Metered<'_>,
        usage: &Usage,
    ) -> Result<(), StoreError> {
        meter_model_tokens(self, work, project, metered, usage).await
    }

    async fn execution(
        &self,
        work: &mut Work,
        project: &ProjectId,
        metered: Metered<'_>,
        executed: Execution,
    ) -> Result<(), StoreError> {
        meter_execution(self, work, project, metered, executed).await
    }

    async fn compute(
        &self,
        work: &mut Work,
        project: &ProjectId,
        metered: Metered<'_>,
        run_micros: u64,
    ) -> Result<(), StoreError> {
        meter_compute(self, work, project, metered, run_micros).await
    }
}
