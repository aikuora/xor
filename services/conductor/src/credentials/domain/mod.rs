//! Credentials' rules, without I/O: what a credential is entered for, where it stands, and what a
//! run that needed a revoked one ends with.

use protocol::ProviderKind;

use crate::governance::Standing;
use crate::ids::CredentialId;

/// What a run that waited on a revoked credential ends with.
pub const REVOKED: &str = "the credential of its connector was revoked";

/// What a credential is for: a connector's calls, or a declared model provider's, whose key it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Connector,
    Model,
}

impl Purpose {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Connector => "connector",
            Self::Model => "model",
        }
    }

    /// The purpose the sealed credential format names.
    pub fn sealed(self) -> protocol::Purpose {
        match self {
            Self::Connector => protocol::Purpose::Connector,
            Self::Model => protocol::Purpose::Model,
        }
    }
}

/// What a credential was entered for: a connector, by its name, or a declared model provider, by
/// its name and the kind the key was entered for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    Connector(String),
    Model { name: String, kind: ProviderKind },
}

impl Holder {
    /// Its purpose and name, which one live credential holds at most.
    pub fn keyed(&self) -> (Purpose, &str) {
        match self {
            Self::Connector(name) => (Purpose::Connector, name),
            Self::Model { name, .. } => (Purpose::Model, name),
        }
    }
}

/// Where a connector's credential, or a model provider's key for a name and kind, stands: live,
/// revoked with no other entered since, or never entered.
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
