//! The system's keychain through keyring-core: the macOS Keychain, the Linux kernel's keyutils, or
//! the Windows Credential Manager. Each platform's credential is the entry of the account
//! `operator` in the service `xor:<host[:port]>`, as `gh` names its own, so each platform shows
//! under its own name; nothing else is kept there.

use keyring_core::{Entry, Error};

use super::super::domain::Address;
use super::super::ports::{Keychain, PortError};

/// The account of every entry: the platform's operator.
const ACCOUNT: &str = "operator";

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

/// The service an entry is kept under: `xor:` and the platform's host and maybe port.
fn service(address: &Address) -> String {
    format!("xor:{}", address.host())
}

fn entry(address: &Address) -> Result<Entry, PortError> {
    Entry::new(&service(address), ACCOUNT).map_err(|error| PortError(error.to_string()))
}

impl Keychain for SystemKeychain {
    fn credential(&self, address: &Address) -> Result<Option<String>, PortError> {
        match entry(address)?.get_password() {
            Ok(text) => Ok(Some(text)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(PortError(error.to_string())),
        }
    }

    fn keep(&self, address: &Address, credential: &str) -> Result<(), PortError> {
        entry(address)?
            .set_password(credential)
            .map_err(|error| PortError(error.to_string()))
    }

    fn forget(&self, address: &Address) -> Result<bool, PortError> {
        match entry(address)?.delete_credential() {
            Ok(()) => Ok(true),
            Err(Error::NoEntry) => Ok(false),
            Err(error) => Err(PortError(error.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_platform_is_its_own_service() {
        let local = Address::parse("http://localhost:8080").unwrap();
        let acme = Address::parse("https://xor.acme.com").unwrap();
        assert_eq!(service(&local), "xor:localhost:8080");
        assert_eq!(service(&acme), "xor:xor.acme.com");
    }
}
