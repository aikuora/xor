//! Where credentials come from.

use super::domain::Credential;

pub trait CredentialSource: Send + Sync {
    /// The credential of `connector`, if it has one.
    fn credential(&self, connector: &str) -> Option<Credential>;
}
