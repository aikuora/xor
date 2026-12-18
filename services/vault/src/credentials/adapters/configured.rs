//! Credentials read from vault's configuration, in plain text, each reaching only its own
//! project's connector.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::ids::ProjectId;

use super::super::domain::Credential;
use super::super::ports::CredentialSource;

#[derive(Clone, Default)]
pub struct ConfiguredCredentials {
    credentials: Arc<BTreeMap<ProjectId, BTreeMap<String, Credential>>>,
}

impl ConfiguredCredentials {
    /// Each project's credentials, by connector.
    pub fn new(credentials: BTreeMap<ProjectId, BTreeMap<String, Credential>>) -> Self {
        Self {
            credentials: Arc::new(credentials),
        }
    }
}

impl CredentialSource for ConfiguredCredentials {
    fn credential(&self, project: &ProjectId, connector: &str) -> Option<Credential> {
        self.credentials.get(project)?.get(connector).cloned()
    }
}
