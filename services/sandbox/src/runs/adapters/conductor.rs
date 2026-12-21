//! `conductor`'s work API, for this sandbox's one project: its runs, the call route each run asks
//! before every call, and the results.

use link::{ClientError, Link};

use super::super::domain::{Asked, Decision, Finished, Work};
use super::super::ports::{CallRoute, PortError, WorkSource};

const HANDED_OUT: u16 = 200;
const NOTHING_QUEUED: u16 = 204;
const DECIDED: u16 = 200;

#[derive(Clone)]
pub struct ConductorWork {
    client: Link,
    project_id: String,
}

impl ConductorWork {
    pub fn new(base: &str, project_id: &str) -> Result<Self, ClientError> {
        Ok(Self {
            client: Link::new(base)?,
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
                let work: protocol::Work = answer.json().map_err(|error| unavailable(&error))?;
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
        let result = protocol::RunResult {
            outcome: if finished.succeeded {
                "succeeded"
            } else {
                "failed"
            }
            .to_owned(),
            output: finished.output,
            startup_micros: finished.startup_micros,
        };
        crate::conductor::store(&self.client, &path, &result)
            .await
            .map_err(PortError)
    }
}

fn work_from_wire(work: protocol::Work) -> Work {
    Work {
        run_id: work.run_id,
        tool: work.tool,
        input: work.input.to_string(),
    }
}

/// `conductor`'s call route, which a run's connector import asks before each call: the same API
/// as the work's, apart so each run's store holds only this.
#[derive(Clone)]
pub struct ConductorCalls(ConductorWork);

impl ConductorCalls {
    pub fn new(base: &str, project_id: &str) -> Result<Self, ClientError> {
        ConductorWork::new(base, project_id).map(Self)
    }
}

impl CallRoute for ConductorCalls {
    async fn ask(&self, run_id: &str, asked: &Asked) -> Result<Decision, String> {
        let path = format!(
            "/internal/v1/projects/{}/runs/{run_id}/calls",
            self.0.project_id
        );
        let body = protocol::AskedCall {
            sequence: asked.sequence,
            endpoint: asked.endpoint.clone(),
            body: asked.body.clone(),
        };
        let unreadable = || "conductor's decision could not be read".to_owned();
        let answer = self
            .0
            .client
            .post_json(&path, &body)
            .await
            .map_err(|_| "conductor could not be asked".to_owned())?;
        if answer.status != DECIDED {
            return Err(format!("conductor answered {}", answer.status));
        }
        let decided: protocol::CallDecision = answer.json().map_err(|_| unreadable())?;
        match (decided.decision.as_str(), decided.request, decided.reason) {
            ("send", Some(request), None) => Ok(Decision::Send(request)),
            ("refused", None, Some(reason)) => Ok(Decision::Refused(reason)),
            _ => Err(unreadable()),
        }
    }
}
