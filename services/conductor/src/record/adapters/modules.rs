//! The record's port to runs, through its public interface.

use crate::database::StoreError;
use crate::governance::Endpoint;
use crate::ids::{ProjectId, RunId};
use crate::runs::{PgRuns, running_call};

use super::super::ports::RunCheck;

impl RunCheck for PgRuns {
    async fn running_endpoint(
        &self,
        project: &ProjectId,
        run: &RunId,
    ) -> Result<Option<Endpoint>, StoreError> {
        running_call(self, project, run).await
    }
}
