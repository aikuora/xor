use std::cell::RefCell;
use std::collections::BTreeMap;

use super::*;

/// The keychain of the tests: entries in memory, `current` among them.
#[derive(Default)]
struct MemoryKeychain {
    credentials: RefCell<BTreeMap<String, String>>,
    current: RefCell<Option<String>>,
}

impl Keychain for MemoryKeychain {
    fn credential(&self, address: &str) -> Result<Option<String>, PortError> {
        Ok(self.credentials.borrow().get(address).cloned())
    }

    fn keep(&self, address: &str, credential: &str) -> Result<(), PortError> {
        self.credentials
            .borrow_mut()
            .insert(address.to_owned(), credential.to_owned());
        Ok(())
    }

    fn current(&self) -> Result<Option<String>, PortError> {
        Ok(self.current.borrow().clone())
    }

    fn choose(&self, address: &str) -> Result<(), PortError> {
        *self.current.borrow_mut() = Some(address.to_owned());
        Ok(())
    }
}

struct Typed(&'static str);

impl Prompt for Typed {
    fn credential(&self, _address: &str) -> Result<String, PortError> {
        Ok(self.0.to_owned())
    }
}

const FIRST: &str = "http://127.0.0.1:8080";
const SECOND: &str = "https://xor.acme.example";

#[test]
fn signing_in_keeps_the_credential_and_chooses_the_platform() {
    let keychain = MemoryKeychain::default();
    let address = login(
        &keychain,
        &Typed("first-secret\n"),
        "HTTP://127.0.0.1:8080/",
    )
    .unwrap();
    assert_eq!(address.as_str(), FIRST);
    let found = session(&keychain, None).unwrap();
    assert_eq!(found.address.as_str(), FIRST);
    assert_eq!(found.credential.expose(), "first-secret");
}

#[test]
fn each_platform_keeps_its_own_credential_and_platform_picks_one() {
    let keychain = MemoryKeychain::default();
    login(&keychain, &Typed("first-secret"), FIRST).unwrap();
    login(&keychain, &Typed("second-secret"), SECOND).unwrap();
    assert_eq!(session(&keychain, None).unwrap().address.as_str(), SECOND);
    let first = session(&keychain, Some(FIRST)).unwrap();
    assert_eq!(first.credential.expose(), "first-secret");
}

#[test]
fn a_command_without_a_session_says_how_to_get_one() {
    let keychain = MemoryKeychain::default();
    assert_eq!(session(&keychain, None), Err(SessionError::NoPlatform));
    let error = session(&keychain, Some(SECOND)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "not signed in to https://xor.acme.example: run `xor login --operator https://xor.acme.example`"
    );
}

#[test]
fn a_bad_address_or_credential_keeps_nothing() {
    let keychain = MemoryKeychain::default();
    assert!(login(&keychain, &Typed("secret"), "xor.acme.example").is_err());
    assert!(login(&keychain, &Typed(" "), FIRST).is_err());
    assert_eq!(keychain.credentials.borrow().len(), 0);
    assert_eq!(*keychain.current.borrow(), None);
}
