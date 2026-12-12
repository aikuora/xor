//! `conductor`'s work API, for this sandbox's one project.

use internal_client::{ClientError, InternalClient};

use super::super::domain::{Finished, Work};
use super::super::ports::{PortError, WorkSource};

const HANDED_OUT: u16 = 200;
const NOTHING_QUEUED: u16 = 204;
const STORED: u16 = 204;

pub struct ConductorWork {
    client: InternalClient,
    project_id: String,
}

impl ConductorWork {
    pub fn new(base: &str, project_id: &str) -> Result<Self, ClientError> {
        Ok(Self {
            client: InternalClient::new(base)?,
            project_id: project_id.to_owned(),
        })
    }
}

fn unavailable(error: &dyn std::fmt::Display) -> PortError {
    PortError(error.to_string())
}

impl WorkSource for ConductorWork {
    async fn next(&self) -> Result<Option<Work>, PortError> {
        let path = format!("/internal/v1/projects/{}/work", self.project_id);
        let answer = self
            .client
            .post_json(&path, &serde_json::Value::Null)
            .await
            .map_err(|error| unavailable(&error))?;
        match answer.status {
            NOTHING_QUEUED => Ok(None),
            HANDED_OUT => {
                let work: wire::Work = answer.json().map_err(|error| unavailable(&error))?;
                Ok(Some(work_from_wire(work)))
            }
            other => Err(unavailable(&format!("conductor answered {other}"))),
        }
    }

    async fn report(&self, run_id: &str, finished: Finished) -> Result<(), PortError> {
        let path = format!(
            "/internal/v1/projects/{}/runs/{run_id}/result",
            self.project_id
        );
        let result = wire::RunResult {
            outcome: if finished.succeeded {
                "succeeded"
            } else {
                "failed"
            }
            .to_owned(),
            output: finished.output,
            startup_micros: finished.startup_micros,
        };
        let answer = self
            .client
            .post_json(&path, &result)
            .await
            .map_err(|error| unavailable(&error))?;
        (answer.status == STORED)
            .then_some(())
            .ok_or_else(|| unavailable(&format!("conductor answered {}", answer.status)))
    }
}

fn work_from_wire(work: wire::Work) -> Work {
    Work {
        run_id: work.run_id,
        tool: work.tool,
        input: work.input.to_string(),
        request: work.request,
    }
}
