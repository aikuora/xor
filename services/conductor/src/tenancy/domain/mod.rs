//! Tenancy's rules, without I/O: what a project's name and its trusted identity providers may be,
//! and whether the team governs it, when a provider's client secret may be sealed, stored or used
//! to sign in, how long a deploy credential lasts and whom it may name, where an invitation is
//! redeemed, and the apps a project trusts.

mod apps;
mod providers;

pub use apps::{App, AppRefusal, AppSecret, is_app};
pub use providers::{Issuers, Provider, ProviderClient, SecretRefusal, SecretState, is_issuer};

use crate::ids::ProjectId;

/// How long a deploy credential lets a builder deploy, in seconds.
pub const DEPLOY_CREDENTIAL_SECONDS: i32 = 3600;
/// The longest project name, in characters.
pub const NAME_MAX_CHARS: usize = 64;
/// The most identity providers a project trusts.
pub const ISSUERS_MAX: usize = 8;
/// The longest subject a deploy credential's person is named by, in characters.
pub const SUBJECT_MAX_CHARS: usize = 255;

/// Why a deploy credential cannot name a person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeployerRefusal {
    /// The subject is empty, too long, or holds a control character.
    Subject,
    /// The issuer is none the project trusts.
    Untrusted,
}

/// Whether a deploy credential may name the person `issuer` vouches for as `subject`: a subject of
/// 1 to `SUBJECT_MAX_CHARS` characters, none of them a control character, at one of `trusted`.
pub fn deployer(
    (issuer, subject): (&str, &str),
    trusted: &[String],
) -> Result<(), DeployerRefusal> {
    let length = subject.chars().count();
    if length == 0 || length > SUBJECT_MAX_CHARS || subject.chars().any(char::is_control) {
        return Err(DeployerRefusal::Subject);
    }
    if trusted.iter().any(|each| each == issuer) {
        Ok(())
    } else {
        Err(DeployerRefusal::Untrusted)
    }
}

/// A project to make: its name, the identity providers it trusts, and whether the builder's team
/// governs it, taking its admins from the team issuer's role claim instead of an invitation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProject {
    pub name: String,
    pub providers: Vec<Provider>,
    pub team: bool,
}

impl NewProject {
    /// Checks a name of printable characters and the providers, at least one, each issuer named
    /// once and one `allowed` lets it trust: a project whose admins redeem its invitation.
    pub fn parse(
        name: &str,
        providers: &[(String, String)],
        allowed: Issuers,
    ) -> Result<Self, String> {
        Self::checked(name, providers, allowed, false)
    }

    /// Checks a team project as `parse` does, but for its providers, which may be none, since they
    /// are for its end users and its admins sign in at the team issuer.
    pub fn parse_team(
        name: &str,
        providers: &[(String, String)],
        allowed: Issuers,
    ) -> Result<Self, String> {
        Self::checked(name, providers, allowed, true)
    }

    fn checked(
        name: &str,
        providers: &[(String, String)],
        allowed: Issuers,
        team: bool,
    ) -> Result<Self, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX_CHARS {
            return Err(format!("the name must be 1 to {NAME_MAX_CHARS} characters"));
        }
        if name.chars().any(char::is_control) {
            return Err("the name holds a control character".to_owned());
        }
        let least = usize::from(!team);
        if providers.len() < least || providers.len() > ISSUERS_MAX {
            return Err(format!("trust {least} to {ISSUERS_MAX} identity providers"));
        }
        let providers = providers
            .iter()
            .map(|(issuer, client_id)| Provider::parse(issuer, client_id, allowed))
            .collect::<Result<Vec<_>, _>>()?;
        let mut unique: Vec<&str> = providers
            .iter()
            .map(|provider| provider.issuer.as_str())
            .collect();
        unique.sort_unstable();
        unique.dedup();
        if unique.len() != providers.len() {
            return Err("an identity provider is named twice".to_owned());
        }
        Ok(Self {
            name: name.to_owned(),
            providers,
            team,
        })
    }
}

/// The path of an invitation, which the platform's address precedes: a page of the project's
/// console, which finds the invitation inside the project.
pub fn invitation_path(project: &ProjectId, token: &str) -> String {
    format!("/console/{project}/invitations/{token}")
}

#[cfg(test)]
mod tests;
