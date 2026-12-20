//! The record's ports to runs, governance and credentials, through their public interfaces.
//! Whether a Grant applies depends on deploys' newest version too, so that port is served by the
//! platform's stores together.

use crate::credentials::standing as credential_standing;
use crate::database::{StoreError, Work};
use crate::governance::{Endpoint, Standing, ToolName, standing};
use crate::ids::{ProjectId, RunId};
use crate::platform::Platform;
use crate::runs::{PgRuns, RunCall, call_of, running_call};

use super::super::ports::{Allowance, RunCheck};

impl RunCheck for PgRuns {
    async fn running_endpoint(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<(ToolName, Endpoint)>, StoreError> {
        running_call(self, project, run).await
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
    async fn grant(
        &self,
        work: &mut Work,
        tool: &ToolName,
        endpoint: &Endpoint,
    ) -> Result<Standing, StoreError> {
        let stores = (&self.governance, &self.deploys);
        standing(stores, work, tool, endpoint).await
    }

    async fn credential(&self, work: &mut Work, connector: &str) -> Result<Standing, StoreError> {
        credential_standing(&self.credentials, work, connector).await
    }
}
