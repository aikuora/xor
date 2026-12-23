//! `conductor`'s answer on which projects have work, which it gives only `sandbox`'s main process.

use link::{Link, Outgoing};

use super::super::ports::{PortError, WorkIndex};

const ANSWERED: u16 = 200;

pub struct ConductorIndex {
    client: Link,
}

impl ConductorIndex {
    /// `conductor` through `client`.
    pub fn new(client: Link) -> Self {
        Self { client }
    }
}

impl WorkIndex for ConductorIndex {
    async fn projects_with_work(&self) -> Result<Vec<String>, PortError> {
        let ask = Outgoing {
            method: "GET",
            path: "/internal/v1/work/projects",
            bearer: None,
            body: None,
        };
        let answer = self
            .client
            .send(ask)
            .await
            .map_err(|error| PortError(error.to_string()))?;
        if answer.status != ANSWERED {
            return Err(PortError(format!("conductor answered {}", answer.status)));
        }
        let index: protocol::ProjectsWithWork = answer
            .json()
            .map_err(|error| PortError(error.to_string()))?;
        Ok(index.projects)
    }
}
