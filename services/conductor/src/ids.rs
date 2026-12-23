//! Identifiers of projects, runs, approvals, operators, versions, deploy credentials, invitations,
//! people, console
//! sessions, governance tokens, admin acts, Grants, credentials and model keys, agents' sessions,
//! their messages and revocations: UUIDs in their textual form, checked where they enter, so the
//! rest of the code never handles a malformed one.

use std::fmt;

use protocol::is_uuid;

/// A text that is not a UUID.
#[derive(Debug, thiserror::Error)]
#[error("`{0}` is not a UUID")]
pub struct NotAnId(pub String);

macro_rules! identifier {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub struct $name(String);

        impl $name {
            /// Accepts the 8-4-4-4-12 hexadecimal form, in any case, and keeps it in lowercase.
            pub fn parse(text: &str) -> Result<Self, NotAnId> {
                if is_uuid(text) {
                    Ok(Self(text.to_ascii_lowercase()))
                } else {
                    Err(NotAnId(text.chars().take(64).collect()))
                }
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

identifier!(
    /// A project: one tenant.
    ProjectId
);
identifier!(
    /// One run of a tool call.
    RunId
);
identifier!(
    /// One call a run asks for, saved the first time it asks: a step of the run.
    StepId
);
identifier!(
    /// One request for approval of an exact effect.
    ApprovalId
);
identifier!(
    /// Who operates the platform and makes its projects.
    OperatorId
);
identifier!(
    /// One version a builder deployed.
    VersionId
);
identifier!(
    /// One credential an operator was given to deploy a project for an hour.
    DeployCredentialId
);
identifier!(
    /// One invitation of a project admin of the project.
    InvitationId
);
identifier!(
    /// Someone a project knows, by issuer and subject.
    PersonId
);
identifier!(
    /// One person's session in console.
    SessionId
);
identifier!(
    /// One admin act a person asked for in console.
    ActId
);
identifier!(
    /// One governance token a governance client was issued, by its `jti`.
    GovernanceTokenId
);
identifier!(
    /// One Grant: what a tool may call at one endpoint, as a project admin approved it.
    GrantId
);
identifier!(
    /// One credential entered for a connector, or one key entered for a declared model provider,
    /// live until it is revoked.
    CredentialId
);
identifier!(
    /// One session an app holds with an agent.
    AgentSessionId
);
identifier!(
    /// One message an app sent to a session, by the id the app made for it.
    MessageId
);
/// One revocation: the id of the Grant or the credential it revoked, which only it ends. It is
/// only ever made from one of those, so it never enters as text.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RevocationId(String);

impl RevocationId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RevocationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<GrantId> for RevocationId {
    fn from(grant: GrantId) -> Self {
        Self(grant.0)
    }
}

impl From<CredentialId> for RevocationId {
    fn from(credential: CredentialId) -> Self {
        Self(credential.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uuid_is_kept_in_lowercase() {
        let id = RunId::parse("5F3C2A10-9B1E-4D3A-8F61-2C7E9D4B8A22").unwrap();
        assert_eq!(id.as_str(), "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22");
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "",
            "5f3c2a10",
            "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a2g",
            "../etc",
            "a\0b",
        ] {
            assert!(ProjectId::parse(text).is_err(), "{text:?}");
        }
    }
}
