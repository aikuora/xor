//! Tenancy's rules, without I/O: what a project's name and its trusted identity providers may be,
//! and how long a deploy credential lasts.

/// How long a deploy credential lets a builder deploy, in seconds.
pub const DEPLOY_CREDENTIAL_SECONDS: i32 = 3600;
/// The longest project name, in characters.
pub const NAME_MAX_CHARS: usize = 64;
/// The longest issuer, in characters.
pub const ISSUER_MAX_CHARS: usize = 1024;
/// The most identity providers a project trusts.
pub const ISSUERS_MAX: usize = 8;

/// A project to make: its name and the identity providers it trusts, at least one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProject {
    pub name: String,
    pub issuers: Vec<String>,
}

impl NewProject {
    /// Checks a name of printable characters and the issuers, each an `https://` URL, named once.
    pub fn parse(name: &str, issuers: &[String]) -> Result<Self, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > NAME_MAX_CHARS {
            return Err(format!("the name must be 1 to {NAME_MAX_CHARS} characters"));
        }
        if name.chars().any(char::is_control) {
            return Err("the name holds a control character".to_owned());
        }
        if issuers.is_empty() || issuers.len() > ISSUERS_MAX {
            return Err(format!("trust 1 to {ISSUERS_MAX} identity providers"));
        }
        if let Some(issuer) = issuers.iter().find(|issuer| !is_issuer(issuer)) {
            let shown: String = issuer.chars().take(80).collect();
            return Err(format!("`{shown}` is not an https:// issuer"));
        }
        let mut unique = issuers.to_vec();
        unique.sort();
        unique.dedup();
        if unique.len() != issuers.len() {
            return Err("an identity provider is named twice".to_owned());
        }
        Ok(Self {
            name: name.to_owned(),
            issuers: issuers.to_vec(),
        })
    }
}

/// An OIDC issuer: an `https://` URL with a host, without spaces.
fn is_issuer(issuer: &str) -> bool {
    issuer.chars().count() <= ISSUER_MAX_CHARS
        && !issuer
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
        && issuer
            .strip_prefix("https://")
            .is_some_and(|rest| rest.split('/').next().is_some_and(|host| !host.is_empty()))
}

/// The path of an invitation, which the platform's address precedes.
pub fn invitation_path(token: &str) -> String {
    format!("/invitations/{token}")
}

#[cfg(test)]
mod tests;
