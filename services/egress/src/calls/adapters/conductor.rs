//! `conductor`'s record, reached through its internal listener: each call before it leaves, and
//! how it ended once it did.

use link::Link;

use super::super::domain::{Call, Outcome, Recorded, Request};
use super::super::ports::{PortError, Recorder};
use super::convert::{answer_to_wire, call_to_wire};

const RECORDS: &str = "/internal/v1/records";
const RECORDED: u16 = 201;

#[derive(Clone)]
pub struct ConductorRecorder {
    client: Link,
}

impl ConductorRecorder {
    /// `conductor`'s internal listener through `client`.
    pub fn new(client: Link) -> Self {
        Self { client }
    }
}

/// What `conductor`, through `client`, answered once it recorded `body` at `path`.
async fn answered<T: serde::de::DeserializeOwned>(
    client: &Link,
    path: &str,
    body: &impl serde::Serialize,
) -> Result<T, PortError> {
    let unavailable = |error: &dyn std::fmt::Display| PortError::Unavailable(error.to_string());
    let answer = client
        .post_json(path, body)
        .await
        .map_err(|error| unavailable(&error))?;
    if answer.status != RECORDED {
        return Err(PortError::Refused(answer.status.to_string()));
    }
    answer.json::<T>().map_err(|error| unavailable(&error))
}

impl Recorder for ConductorRecorder {
    async fn record(&self, call: &Call) -> Result<Recorded, PortError> {
        let recorded: protocol::CallRecorded =
            answered(&self.client, RECORDS, &call_to_wire(call)).await?;
        Ok(Recorded {
            entry: recorded.entry_id,
            method: recorded.call.method,
            path: recorded.call.path,
            facts: recorded.call.facts,
        })
    }

    async fn outcome(
        &self,
        (request, entry): (&Request, i64),
        outcome: Outcome<'_>,
    ) -> Result<(), PortError> {
        let connector_call = match outcome {
            Outcome::Answered(answer) => {
                protocol::ConnectorCallOutcome::Answered(answer_to_wire(answer.clone()))
            }
            Outcome::Uncertain => protocol::ConnectorCallOutcome::Uncertain {},
        };
        let outcome = protocol::Outcome {
            project_id: request.project_id.clone(),
            model_call: None,
            connector_call: Some(connector_call),
        };
        let path = format!("{RECORDS}/{entry}/outcome");
        let _: protocol::Recorded = answered(&self.client, &path, &outcome).await?;
        Ok(())
    }
}
