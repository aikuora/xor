use std::cell::RefCell;
use std::collections::BTreeMap;

use super::*;

/// The keychain of the tests: credentials in memory.
#[derive(Default)]
struct MemoryKeychain(RefCell<BTreeMap<String, String>>);

impl Keychain for MemoryKeychain {
    fn credential(&self, address: &Address) -> Result<Option<String>, PortError> {
        Ok(self.0.borrow().get(address.as_str()).cloned())
    }

    fn keep(&self, address: &Address, credential: &str) -> Result<(), PortError> {
        self.0
            .borrow_mut()
            .insert(address.to_string(), credential.to_owned());
        Ok(())
    }

    fn forget(&self, address: &Address) -> Result<bool, PortError> {
        Ok(self.0.borrow_mut().remove(address.as_str()).is_some())
    }
}

/// The chosen platform of the tests, in memory.
#[derive(Default)]
struct MemoryChoice(RefCell<Option<String>>);

impl Choice for MemoryChoice {
    fn current(&self) -> Result<Option<String>, PortError> {
        Ok(self.0.borrow().clone())
    }

    fn choose(&self, address: &str) -> Result<(), PortError> {
        *self.0.borrow_mut() = Some(address.to_owned());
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
    let (keychain, choice) = (MemoryKeychain::default(), MemoryChoice::default());
    let address = login(
        &keychain,
        &choice,
        &Typed("first-secret\n"),
        "HTTP://127.0.0.1:8080/",
    )
    .unwrap();
    assert_eq!(address.as_str(), FIRST);
    assert_eq!(*choice.0.borrow(), Some(FIRST.to_owned()));
    let found = session(&keychain, &choice, None).unwrap();
    assert_eq!(found.address.as_str(), FIRST);
    assert_eq!(found.credential.expose(), "first-secret");
}

#[test]
fn each_platform_keeps_its_own_credential_and_platform_picks_one() {
    let (keychain, choice) = (MemoryKeychain::default(), MemoryChoice::default());
    login(&keychain, &choice, &Typed("first-secret"), FIRST).unwrap();
    login(&keychain, &choice, &Typed("second-secret"), SECOND).unwrap();
    assert_eq!(
        session(&keychain, &choice, None).unwrap().address.as_str(),
        SECOND
    );
    let first = session(&keychain, &choice, Some(FIRST)).unwrap();
    assert_eq!(first.credential.expose(), "first-secret");
}

#[test]
fn a_command_without_a_session_says_how_to_get_one() {
    let (keychain, choice) = (MemoryKeychain::default(), MemoryChoice::default());
    assert_eq!(
        session(&keychain, &choice, None),
        Err(SessionError::NoPlatform)
    );
    let error = session(&keychain, &choice, Some(SECOND)).unwrap_err();
    assert_eq!(
        error.to_string(),
        "not signed in to https://xor.acme.example: run `xor login --operator https://xor.acme.example`"
    );
}

#[test]
fn a_bad_address_or_credential_keeps_nothing() {
    let (keychain, choice) = (MemoryKeychain::default(), MemoryChoice::default());
    assert!(login(&keychain, &choice, &Typed("secret"), "xor.acme.example").is_err());
    assert!(login(&keychain, &choice, &Typed(" "), FIRST).is_err());
    assert_eq!(keychain.0.borrow().len(), 0);
    assert_eq!(*choice.0.borrow(), None);
}

#[test]
fn signing_out_forgets_only_that_platforms_credential() {
    let (keychain, choice) = (MemoryKeychain::default(), MemoryChoice::default());
    login(&keychain, &choice, &Typed("first-secret"), FIRST).unwrap();
    login(&keychain, &choice, &Typed("second-secret"), SECOND).unwrap();
    let (address, forgotten) = logout(&keychain, "HTTP://127.0.0.1:8080/").unwrap();
    assert_eq!((address.as_str(), forgotten), (FIRST, true));
    assert!(!logout(&keychain, FIRST).unwrap().1);
    assert!(matches!(
        session(&keychain, &choice, Some(FIRST)),
        Err(SessionError::NotSignedIn(_))
    ));
    assert_eq!(
        session(&keychain, &choice, None)
            .unwrap()
            .credential
            .expose(),
        "second-secret"
    );
}
