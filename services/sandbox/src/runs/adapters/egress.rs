//! `egress`, the only way a run's call leaves.

use internal_client::{ClientError, InternalClient};

use super::super::domain::{Answer, Request};
use super::super::ports::Egress;

const ANSWERED: u16 = 200;

#[derive(Clone)]
pub struct EgressGate {
    client: InternalClient,
}

impl EgressGate {
    pub fn new(base: &str) -> Result<Self, ClientError> {
        Ok(Self {
            client: InternalClient::new(base)?,
        })
    }
}

impl Egress for EgressGate {
    async fn send(&self, request: &Request, body: String) -> Result<Answer, String> {
        let call = wire::Call {
            request: request.clone(),
            body,
        };
        let answer = self
            .client
            .post_json("/v1/calls", &call)
            .await
            .map_err(|_| "egress could not be reached".to_owned())?;
        if answer.status != ANSWERED {
            let error: Result<wire::Error, _> = answer.json();
            return Err(error.map_or_else(|_| "egress refused the call".to_owned(), |e| e.error));
        }
        let answer: wire::Answer = answer
            .json()
            .map_err(|_| "egress answered something else".to_owned())?;
        Ok(Answer {
            status: answer.status,
            body: answer.body,
        })
    }
}
