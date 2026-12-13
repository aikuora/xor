//! Signing in to a platform and out of it, and finding the session a command runs with.

use super::domain::{Address, Credential, Refusal};
use super::ports::{Choice, Keychain, PortError, Prompt};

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
    #[error("the configuration folder failed: {0}")]
    Choice(PortError),
    #[error("the credential could not be read: {0}")]
    Prompt(PortError),
}

/// Asks for the operator credential of `address`, keeps it in the keychain for that platform and
/// makes the platform the one later commands use.
pub fn login(
    keychain: &impl Keychain,
    choice: &impl Choice,
    prompt: &impl Prompt,
    address: &str,
) -> Result<Address, SessionError> {
    let address = Address::parse(address)?;
    let text = prompt
        .credential(address.as_str())
        .map_err(SessionError::Prompt)?;
    let credential = Credential::parse(&text)?;
    keychain
        .keep(&address, credential.expose())
        .map_err(SessionError::Keychain)?;
    choice
        .choose(address.as_str())
        .map_err(SessionError::Choice)?;
    Ok(address)
}

/// Removes the operator credential of `address` from the keychain; whether one was kept.
pub fn logout(keychain: &impl Keychain, address: &str) -> Result<(Address, bool), SessionError> {
    let address = Address::parse(address)?;
    let forgotten = keychain.forget(&address).map_err(SessionError::Keychain)?;
    Ok((address, forgotten))
}

/// The session of `platform`, or of the current platform when none is given.
pub fn session(
    keychain: &impl Keychain,
    choice: &impl Choice,
    platform: Option<&str>,
) -> Result<Session, SessionError> {
    let chosen = match platform {
        Some(address) => address.to_owned(),
        None => choice
            .current()
            .map_err(SessionError::Choice)?
            .ok_or(SessionError::NoPlatform)?,
    };
    let address = Address::parse(&chosen)?;
    let kept = keychain
        .credential(&address)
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
