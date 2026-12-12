//! `vault`'s credential API.

use internal_client::{ClientError, InternalClient};

use super::super::domain::{Request, Secret};
use super::super::ports::{CredentialStore, PortError};
use super::convert::request_to_wire;

const CREDENTIALS: &str = "/v1/credentials";
const FOUND: u16 = 200;

#[derive(Clone)]
pub struct VaultCredentials {
    client: InternalClient,
}

impl VaultCredentials {
    pub fn new(base: &str) -> Result<Self, ClientError> {
        Ok(Self {
            client: InternalClient::new(base)?,
        })
    }
}

impl CredentialStore for VaultCredentials {
    async fn credential(&self, request: &Request) -> Result<Secret, PortError> {
        let body = wire::CredentialRequest {
            request: request_to_wire(request),
        };
        let answer = self
            .client
            .post_json(CREDENTIALS, &body)
            .await
            .map_err(|error| PortError::Unavailable(error.to_string()))?;
        if answer.status != FOUND {
            return Err(PortError::Refused(answer.status.to_string()));
        }
        let credential: wire::Credential = answer
            .json()
            .map_err(|error| PortError::Unavailable(error.to_string()))?;
        Secret::new(credential.secret).ok_or_else(|| PortError::Refused("empty".to_owned()))
    }
}
