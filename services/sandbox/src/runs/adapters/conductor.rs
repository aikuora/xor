//! `conductor`'s work API, for this sandbox's one project: its runs, each with its version's
//! component, the call route each run asks before every call, and how each attempt ended.

use link::Link;

use super::super::domain::{Answer, Asked, Decision, Finished, Tools, Work};
use super::super::ports::{CallRoute, ComponentSource, PortError, WorkSource};

const HANDED_OUT: u16 = 200;
const NOTHING_QUEUED: u16 = 204;
const DECIDED: u16 = 200;
const ANSWERED: u16 = 200;

#[derive(Clone)]
pub struct ConductorWork {
    client: Link,
    project_id: String,
}

impl ConductorWork {
    /// `conductor` through `client`, for the project `project_id`.
    pub fn new(client: Link, project_id: &str) -> Self {
        Self {
            client,
            project_id: project_id.to_owned(),
        }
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
            outcome: finished.outcome.as_str().to_owned(),
            output: finished.output,
            startup_micros: finished.startup_micros,
            run_micros: finished.run_micros,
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
        tools: Tools::named(work.version_id, work.component_sha256),
    }
}

/// `conductor`'s answer of the component an active version of this sandbox's project kept, read
/// whole up to the largest component a build may keep.
pub struct ConductorComponents {
    client: Link,
    project_id: String,
}

impl ConductorComponents {
    /// `conductor` through `client`, for the project `project_id`.
    pub fn new(client: Link, project_id: &str) -> Self {
        Self {
            client: client.with_answer_limit(protocol::COMPONENT_MAX_BYTES),
            project_id: project_id.to_owned(),
        }
    }
}

impl ComponentSource for ConductorComponents {
    async fn component(&self, version: &str) -> Result<Vec<u8>, PortError> {
        let path = format!(
            "/internal/v1/projects/{}/versions/{version}/component",
            self.project_id
        );
        let answer = crate::conductor::read(&self.client, &path)
            .await
            .map_err(PortError)?;
        if answer.status != ANSWERED {
            return Err(unavailable(&format!(
                "conductor answered {}",
                answer.status
            )));
        }
        Ok(answer.body)
    }
}

/// `conductor`'s call route, which a run's connector import asks before each call: the same API
/// as the work's, apart so each run's store holds only this.
#[derive(Clone)]
pub struct ConductorCalls(ConductorWork);

impl ConductorCalls {
    /// `conductor` through `client`, for the project `project_id`.
    pub fn new(client: Link, project_id: &str) -> Self {
        Self(ConductorWork::new(client, project_id))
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
        let given = (decided.request, decided.answer, decided.reason);
        match (decided.decision.as_str(), given) {
            ("send", (Some(request), None, None)) => Ok(Decision::Send(request)),
            ("replay", (None, Some(answer), None)) => Ok(Decision::Replay(Answer {
                status: answer.status,
                body: answer.body,
            })),
            ("wait", (None, None, None)) => Ok(Decision::Wait),
            ("refused", (None, None, Some(reason))) => Ok(Decision::Refused(reason)),
            _ => Err(unreadable()),
        }
    }
}
