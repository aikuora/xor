//! `conductor`'s record of model calls, reached through its internal listener: each call before it
//! leaves, and its outcome once.

use link::{ClientError, Link};
use protocol::{ModelCallRecord, Outcome, Recorded};

use super::super::ports::{PortError, Records};

const MODEL_CALLS: &str = "/internal/v1/model-calls";
const RECORDED: u16 = 201;
/// What `conductor` answers when it refuses to record: malformed, or not the current step.
const REFUSALS: [u16; 3] = [400, 404, 409];

#[derive(Clone)]
pub struct ConductorRecords {
    client: Link,
}

impl ConductorRecords {
    /// `conductor`'s internal listener at `base`.
    ///
    /// # Errors
    ///
    /// When `base` is not an http or https URL.
    pub fn new(base: &str) -> Result<Self, ClientError> {
        Ok(Self {
            client: Link::new(base)?,
        })
    }

    /// The entry `conductor` recorded at `path` for `body`.
    async fn post(&self, path: &str, body: &impl serde::Serialize) -> Result<i64, PortError> {
        let unavailable = |error: ClientError| PortError::Unavailable(error.to_string());
        let answer = self
            .client
            .post_json(path, body)
            .await
            .map_err(unavailable)?;
        if REFUSALS.contains(&answer.status) {
            return Err(PortError::Refused(answer.status.to_string()));
        }
        if answer.status != RECORDED {
            return Err(PortError::Unavailable(answer.status.to_string()));
        }
        let recorded: Recorded = answer.json().map_err(unavailable)?;
        Ok(recorded.entry_id)
    }
}

impl Records for ConductorRecords {
    async fn record(&self, call: &ModelCallRecord) -> Result<i64, PortError> {
        self.post(MODEL_CALLS, call).await
    }

    async fn outcome(&self, entry: i64, outcome: &Outcome) -> Result<(), PortError> {
        let path = format!("/internal/v1/records/{entry}/outcome");
        self.post(&path, outcome).await.map(drop)
    }
}
