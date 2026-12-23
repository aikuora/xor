//! The external systems, one configured base URL per connector, and nowhere else.

use std::collections::BTreeMap;
use std::sync::Arc;

use link::{ClientError, Link, Outgoing};

use super::super::domain::{Answer, Leaving, Secret};
use super::super::ports::{ExternalSystem, PortError};

/// The largest answer egress reads from an external system, the largest output a run may report.
const ANSWER_LIMIT_BYTES: usize = 64 * 1024;

#[derive(Clone)]
pub struct Connectors {
    clients: Arc<BTreeMap<String, Link>>,
}

impl Connectors {
    /// A client per connector, from each one's base URL.
    pub fn new(bases: &BTreeMap<String, String>) -> Result<Self, ClientError> {
        let clients = bases
            .iter()
            .map(|(connector, base)| {
                let client = Link::new(base)?.with_answer_limit(ANSWER_LIMIT_BYTES);
                Ok((connector.clone(), client))
            })
            .collect::<Result<_, ClientError>>()?;
        Ok(Self {
            clients: Arc::new(clients),
        })
    }
}

impl ExternalSystem for Connectors {
    /// Sends `call`, its method, path and body as recorded, to its request's connector, with the
    /// headers egress writes: the credential, and the step as its idempotency key, beside the host
    /// and length `link` writes from its address and its body; a call with no facts carries no
    /// body.
    async fn send(&self, call: &Leaving, secret: &Secret) -> Result<Answer, PortError> {
        let request = &call.request.call;
        let client = self
            .clients
            .get(&request.connector)
            .ok_or_else(|| PortError::Refused("no such connector".to_owned()))?;
        let outgoing = Outgoing {
            method: &call.method,
            path: &call.path,
            bearer: Some(secret.reveal()),
            body: (!call.body.is_empty()).then(|| call.body.clone().into_bytes()),
        };
        let answer = client
            .send_idempotent(outgoing, &request.step_id)
            .await
            .map_err(|error| PortError::Unavailable(error.to_string()))?;
        Ok(Answer {
            status: answer.status,
            body: String::from_utf8_lossy(&answer.body).into_owned(),
        })
    }
}
