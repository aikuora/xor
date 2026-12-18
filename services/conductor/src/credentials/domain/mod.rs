//! Credentials' rules, without I/O: where a connector's credential stands, and what a run that
//! needed a revoked one ends with.

use crate::governance::Standing;
use crate::ids::CredentialId;

/// What a run that waited on a revoked credential ends with.
pub const REVOKED: &str = "the credential of its connector was revoked";

/// Where a connector's credential stands: live, revoked with no other entered since, or never
/// entered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialState {
    Live(CredentialId),
    Revoked(CredentialId),
    None,
}

impl CredentialState {
    /// What it means for a call through the connector: allowed only while one is live.
    pub fn standing(&self) -> Standing {
        match self {
            Self::Live(_) => Standing::Applies,
            Self::Revoked(id) => Standing::Revoked(id.clone().into()),
            Self::None => Standing::Missing,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Live(_) => "live",
            Self::Revoked(_) => "revoked",
            Self::None => "none",
        }
    }

    pub fn id(&self) -> Option<&CredentialId> {
        match self {
            Self::Live(id) | Self::Revoked(id) => Some(id),
            Self::None => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_live_credential_allows_a_call() {
        let id = CredentialId::parse("4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d").unwrap();
        assert_eq!(
            CredentialState::Live(id.clone()).standing(),
            Standing::Applies
        );
        assert_eq!(
            CredentialState::Revoked(id.clone()).standing(),
            Standing::Revoked(id.into())
        );
        assert_eq!(CredentialState::None.standing(), Standing::Missing);
    }
}
