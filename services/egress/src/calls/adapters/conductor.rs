//! `conductor`'s record, reached through its internal listener: each call before it leaves, and
//! how it ended once it did.

use link::{ClientError, Link};

use super::super::domain::{Call, Outcome};
use super::super::ports::{PortError, Recorder};
use super::convert::{answer_to_wire, call_to_wire};

const RECORDS: &str = "/internal/v1/records";
const RECORDED: u16 = 201;

#[derive(Clone)]
pub struct ConductorRecorder {
    client: Link,
}

impl ConductorRecorder {
    pub fn new(base: &str) -> Result<Self, ClientError> {
        Ok(Self {
            client: Link::new(base)?,
        })
    }
}

/// The entry `conductor`, through `client`, recorded at `path` for `body`.
async fn recorded(
    client: &Link,
    path: &str,
    body: &impl serde::Serialize,
) -> Result<i64, PortError> {
    let unavailable = |error: &dyn std::fmt::Display| PortError::Unavailable(error.to_string());
    let answer = client
        .post_json(path, body)
        .await
        .map_err(|error| unavailable(&error))?;
    if answer.status != RECORDED {
        return Err(PortError::Refused(answer.status.to_string()));
    }
    answer
        .json::<protocol::Recorded>()
        .map(|recorded| recorded.entry_id)
        .map_err(|error| unavailable(&error))
}

impl Recorder for ConductorRecorder {
    async fn record(&self, call: &Call) -> Result<i64, PortError> {
        recorded(&self.client, RECORDS, &call_to_wire(call)).await
    }

    async fn outcome(
        &self,
        (call, entry): (&Call, i64),
        outcome: Outcome<'_>,
    ) -> Result<(), PortError> {
        let connector_call = match outcome {
            Outcome::Answered(answer) => {
                protocol::ConnectorCallOutcome::Answered(answer_to_wire(answer.clone()))
            }
            Outcome::Uncertain => protocol::ConnectorCallOutcome::Uncertain {},
        };
        let outcome = protocol::Outcome {
            project_id: call.request.project_id.clone(),
            model_call: None,
            connector_call: Some(connector_call),
        };
        let path = format!("{RECORDS}/{entry}/outcome");
        recorded(&self.client, &path, &outcome).await.map(drop)
    }
}
