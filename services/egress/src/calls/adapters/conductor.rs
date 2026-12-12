//! `conductor`'s record, reached through its internal listener.

use link::{ClientError, Link};

use super::super::domain::Call;
use super::super::ports::{PortError, Recorder};
use super::convert::call_to_wire;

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

impl Recorder for ConductorRecorder {
    async fn record(&self, call: &Call) -> Result<(), PortError> {
        let answer = self
            .client
            .post_json(RECORDS, &call_to_wire(call))
            .await
            .map_err(|error| PortError::Unavailable(error.to_string()))?;
        if answer.status != RECORDED {
            return Err(PortError::Refused(answer.status.to_string()));
        }
        answer
            .json::<protocol::Recorded>()
            .map(drop)
            .map_err(|error| PortError::Unavailable(error.to_string()))
    }
}
