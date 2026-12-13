//! Signing in to a platform, and finding the session a command runs with.

use super::domain::{Address, Credential, Refusal};
use super::ports::{Keychain, PortError, Prompt};

/// The platform a command talks to and the operator credential kept for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub address: Address,
    pub credential: Credential,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SessionError {
    #[error(transparent)]
    Refused(#[from] Refusal),
    #[error("no platform chosen: run `xor login --operator <address>`, or pass `--platform`")]
    NoPlatform,
    #[error("not signed in to {0}: run `xor login --operator {0}`")]
    NotSignedIn(Address),
    #[error("the keychain failed: {0}")]
    Keychain(PortError),
    #[error("the credential could not be read: {0}")]
    Prompt(PortError),
}

/// Asks for the operator credential of `address`, keeps it in the keychain for that platform and
/// makes the platform the one later commands use.
pub fn login(
    keychain: &impl Keychain,
    prompt: &impl Prompt,
    address: &str,
) -> Result<Address, SessionError> {
    let address = Address::parse(address)?;
    let text = prompt
        .credential(address.as_str())
        .map_err(SessionError::Prompt)?;
    let credential = Credential::parse(&text)?;
    keychain
        .keep(address.as_str(), credential.expose())
        .map_err(SessionError::Keychain)?;
    keychain
        .choose(address.as_str())
        .map_err(SessionError::Keychain)?;
    Ok(address)
}

/// The session of `platform`, or of the current platform when none is given.
pub fn session(keychain: &impl Keychain, platform: Option<&str>) -> Result<Session, SessionError> {
    let chosen = match platform {
        Some(address) => address.to_owned(),
        None => keychain
            .current()
            .map_err(SessionError::Keychain)?
            .ok_or(SessionError::NoPlatform)?,
    };
    let address = Address::parse(&chosen)?;
    let kept = keychain
        .credential(address.as_str())
        .map_err(SessionError::Keychain)?
        .ok_or_else(|| SessionError::NotSignedIn(address.clone()))?;
    let credential = Credential::parse(&kept)?;
    Ok(Session {
        address,
        credential,
    })
}

#[cfg(test)]
mod tests;
