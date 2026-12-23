//! `vault`'s credential API, asked for a project's OIDC client secret with egress's service key.

use link::{Link, Outgoing};

use super::super::domain::ClientSecret;
use super::super::ports::{PortError, SecretStore};

const CREDENTIALS: &str = "/v1/credentials";
const OPENED: u16 = 200;
/// `vault`'s answer when the project has no client secret for the provider.
const NONE: u16 = 404;

pub struct VaultSecrets {
    client: Link,
    /// egress's service key, sent as the bearer credential.
    key: String,
}

impl VaultSecrets {
    /// `vault` through `client`, asked with egress's service `key`.
    pub fn new(client: Link, key: &str) -> Self {
        let key = key.to_owned();
        Self { client, key }
    }
}

impl SecretStore for VaultSecrets {
    async fn client_secret(
        &self,
        project_id: &str,
        issuer: &str,
    ) -> Result<ClientSecret, PortError> {
        let asked = protocol::CredentialRequest::OidcClient {
            project_id: project_id.to_owned(),
            issuer: issuer.to_owned(),
        };
        let body = serde_json::to_vec(&asked).map_err(|_| PortError::Unavailable)?;
        let answer = self
            .client
            .send(Outgoing {
                method: "POST",
                path: CREDENTIALS,
                bearer: Some(&self.key),
                body: Some(body),
            })
            .await
            .map_err(|_| PortError::Unavailable)?;
        match answer.status {
            OPENED => {}
            NONE => return Err(PortError::Refused),
            _ => return Err(PortError::Unavailable),
        }
        let opened: protocol::Credential = answer.json().map_err(|_| PortError::Unavailable)?;
        ClientSecret::new(opened.secret).ok_or(PortError::Refused)
    }
}
