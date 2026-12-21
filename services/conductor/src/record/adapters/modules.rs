//! The record's ports to runs, governance, credentials, deploys and metering, through their public
//! interfaces. Whether a Grant applies depends on deploys' newest version too, so that port is
//! served by the platform's stores together.

use protocol::{ModelProvider, Usage};

use crate::credentials::{model_key_standing, standing as credential_standing};
use crate::database::{StoreError, Work};
use crate::deploys::{PgDeploys, newest_agent};
use crate::governance::{Endpoint, Standing, ToolName, called, writes};
use crate::ids::{ProjectId, RunId};
use crate::metering::{PgMetering, meter_model_tokens};
use crate::platform::Platform;
use crate::runs::{PgRuns, RunCall, call_of, running_tool};

use super::super::ports::{Agents, Allowance, Meter, RunCheck};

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
}

impl Allowance for Platform {
    async fn called(
        &self,
        work: &mut Work,
        tool: &ToolName,
        named: (&str, &str),
    ) -> Result<Option<(Endpoint, Standing)>, StoreError> {
        let stores = (&self.governance, &self.deploys);
        called(stores, work, tool, named).await
    }

    async fn writes(&self, work: &mut Work, tool: &ToolName) -> Result<Vec<Endpoint>, StoreError> {
        writes(&self.governance, work, tool).await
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
        entry: (i64, &Usage),
    ) -> Result<(), StoreError> {
        meter_model_tokens(self, work, project, entry).await
    }
}
