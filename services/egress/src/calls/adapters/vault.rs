//! `vault`'s credential API, which answers only egress's service key, for the request `conductor`
//! signed.

use std::sync::Arc;

use link::{ClientError, Link, Outgoing};

use super::super::domain::{Request, Secret};
use super::super::ports::{CredentialStore, PortError};

const CREDENTIALS: &str = "/v1/credentials";
const FOUND: u16 = 200;

#[derive(Clone)]
pub struct VaultCredentials {
    client: Link,
    key: Arc<str>,
}

impl VaultCredentials {
    /// `vault` through `client`, asked with egress's service `key`.
    pub fn new(client: Link, key: &str) -> Self {
        Self {
            client,
            key: Arc::from(key),
        }
    }
}

impl CredentialStore for VaultCredentials {
    async fn credential(&self, request: &Request) -> Result<Secret, PortError> {
        let unavailable = |error: ClientError| PortError::Unavailable(error.to_string());
        let body = protocol::CredentialRequest {
            request: request.signed.clone(),
        };
        let outgoing = Outgoing {
            method: "POST",
            path: CREDENTIALS,
            bearer: Some(&self.key),
            body: Some(serde_json::to_vec(&body).map_err(|error| unavailable(error.into()))?),
        };
        let answer = self.client.send(outgoing).await.map_err(unavailable)?;
        if answer.status != FOUND {
            return Err(PortError::Refused(answer.status.to_string()));
        }
        let credential: protocol::Credential = answer.json().map_err(unavailable)?;
        Secret::new(credential.secret).ok_or_else(|| PortError::Refused("empty".to_owned()))
    }
}
