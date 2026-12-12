//! A credential, which never shows itself where it could be logged or printed.

use std::fmt;

/// A secret that opens a connector's external system.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential(String);

impl Credential {
    /// A credential is never empty.
    pub fn new(secret: String) -> Option<Self> {
        (!secret.is_empty()).then_some(Self(secret))
    }

    /// The secret itself, for the one answer that hands it to `egress`.
    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Credential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Credential(hidden)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_debug_form_hides_the_secret() {
        let credential = Credential::new("a-key".to_owned()).unwrap();
        assert_eq!(format!("{credential:?}"), "Credential(hidden)");
        assert_eq!(credential.reveal(), "a-key");
    }

    #[test]
    fn an_empty_secret_is_no_credential() {
        assert!(Credential::new(String::new()).is_none());
    }
}
