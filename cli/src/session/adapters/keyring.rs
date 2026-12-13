//! The system's keychain through keyring-core: the macOS Keychain, the Linux kernel's keyutils, or
//! the Windows Credential Manager. Each platform's credential is an entry of the service `xor`
//! named by its address; the current platform is one more entry.

use keyring_core::{Entry, Error};

use super::super::ports::{Keychain, PortError};

const SERVICE: &str = "xor";
/// The entry that holds the current platform's address; no address can have this name.
const CURRENT: &str = "current platform";

pub struct SystemKeychain;

impl SystemKeychain {
    /// Makes the system's store the one keyring-core uses.
    pub fn new() -> Result<Self, PortError> {
        set_store().map_err(|error| PortError(error.to_string()))?;
        Ok(Self)
    }
}

#[cfg(target_os = "macos")]
fn set_store() -> keyring_core::Result<()> {
    keyring_core::set_default_store(apple_native_keyring_store::keychain::Store::new()?);
    Ok(())
}

#[cfg(target_os = "linux")]
fn set_store() -> keyring_core::Result<()> {
    keyring_core::set_default_store(linux_keyutils_keyring_store::Store::new()?);
    Ok(())
}

#[cfg(target_os = "windows")]
fn set_store() -> keyring_core::Result<()> {
    keyring_core::set_default_store(windows_native_keyring_store::Store::new()?);
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn set_store() -> keyring_core::Result<()> {
    Err(Error::NotSupportedByStore(
        "this system has no keychain xor can use".to_owned(),
    ))
}

fn read(user: &str) -> Result<Option<String>, PortError> {
    let found = Entry::new(SERVICE, user).and_then(|entry| entry.get_password());
    match found {
        Ok(text) => Ok(Some(text)),
        Err(Error::NoEntry) => Ok(None),
        Err(error) => Err(PortError(error.to_string())),
    }
}

fn write(user: &str, text: &str) -> Result<(), PortError> {
    Entry::new(SERVICE, user)
        .and_then(|entry| entry.set_password(text))
        .map_err(|error| PortError(error.to_string()))
}

impl Keychain for SystemKeychain {
    fn credential(&self, address: &str) -> Result<Option<String>, PortError> {
        read(address)
    }

    fn keep(&self, address: &str, credential: &str) -> Result<(), PortError> {
        write(address, credential)
    }

    fn current(&self) -> Result<Option<String>, PortError> {
        read(CURRENT)
    }

    fn choose(&self, address: &str) -> Result<(), PortError> {
        write(CURRENT, address)
    }
}
