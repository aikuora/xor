//! Opening the one credential a request's connector needs.

use super::domain::Credential;
use super::ports::CredentialSource;

pub fn open_credential(source: &impl CredentialSource, connector: &str) -> Option<Credential> {
    source.credential(connector)
}
