//! `vault`'s model keys: a model call asks only for its provider's key, by the provider's name and
//! kind, never a connector's credential.

use std::sync::Arc;

use link::{ClientError, Link, Outgoing};
use protocol::{Credential, CredentialRequest, ModelProvider};

use super::super::domain::Key;
use super::super::ports::{Keys, PortError};

const CREDENTIALS: &str = "/v1/credentials";
const OPENED: u16 = 200;

#[derive(Clone)]
pub struct VaultKeys {
    client: Link,
    service_key: Arc<str>,
}

impl VaultKeys {
    /// `vault` at `base`, asked with egress's `service_key`.
    ///
    /// # Errors
    ///
    /// When `base` is not an http or https URL.
    pub fn new(base: &str, service_key: &str) -> Result<Self, ClientError> {
        Ok(Self {
            client: Link::new(base)?,
            service_key: Arc::from(service_key),
        })
    }
}

impl Keys for VaultKeys {
    async fn key(&self, project_id: &str, provider: &ModelProvider) -> Result<Key, PortError> {
        let asked = CredentialRequest::Model {
            project_id: project_id.to_owned(),
            provider: provider.clone(),
        };
        let body = serde_json::to_vec(&asked)
            .map_err(|error| PortError::Unavailable(error.to_string()))?;
        let opened = self
            .client
            .send(Outgoing {
                method: "POST",
                path: CREDENTIALS,
                bearer: Some(&self.service_key),
                body: Some(body),
            })
            .await
            .map_err(|error| PortError::Unavailable(error.to_string()))?;
        if opened.status != OPENED {
            return Err(PortError::Refused(opened.status.to_string()));
        }
        let credential: Credential = opened
            .json()
            .map_err(|error| PortError::Unavailable(error.to_string()))?;
        Key::new(credential.secret).ok_or_else(|| PortError::Refused("an empty key".to_owned()))
    }
}
