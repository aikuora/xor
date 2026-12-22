//! Tenancy's rules, without I/O: what a project's name and its trusted identity providers may be,
//! when a provider's client secret may be sealed, stored or used to sign in, how long a deploy
//! credential lasts, where an invitation is redeemed, and the apps a project trusts.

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

/// A project to make: its name and the identity providers it trusts, at least one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProject {
    pub name: String,
    pub providers: Vec<Provider>,
}

impl NewProject {
    /// Checks a name of printable characters and the providers, each issuer named once and one
    /// `allowed` lets it trust.
    pub fn parse(
        name: &str,
        providers: &[(String, String)],
        allowed: Issuers,
    ) -> Result<Self, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX_CHARS {
            return Err(format!("the name must be 1 to {NAME_MAX_CHARS} characters"));
        }
        if name.chars().any(char::is_control) {
            return Err("the name holds a control character".to_owned());
        }
        if providers.is_empty() || providers.len() > ISSUERS_MAX {
            return Err(format!("trust 1 to {ISSUERS_MAX} identity providers"));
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
