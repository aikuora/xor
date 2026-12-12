//! Credentials read from vault's configuration, in plain text.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::super::domain::Credential;
use super::super::ports::CredentialSource;

#[derive(Clone)]
pub struct ConfiguredCredentials {
    credentials: Arc<BTreeMap<String, Credential>>,
}

impl ConfiguredCredentials {
    pub fn new(credentials: BTreeMap<String, Credential>) -> Self {
        Self {
            credentials: Arc::new(credentials),
        }
    }
}

impl CredentialSource for ConfiguredCredentials {
    fn credential(&self, connector: &str) -> Option<Credential> {
        self.credentials.get(connector).cloned()
    }
}
