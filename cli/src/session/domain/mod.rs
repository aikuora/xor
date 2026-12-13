//! Platform addresses and credentials, as the command line accepts them.

use std::fmt;

/// The longest credential accepted; the platform's are UUIDs.
const CREDENTIAL_MAX_CHARS: usize = 256;

/// Why an address or a credential is refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    #[error(
        "`{0}` is not a platform address: give `http://` or `https://`, a host and maybe a port"
    )]
    Address(String),
    #[error("the credential is empty, too long or holds spaces")]
    Credential,
}

/// A platform's address: `http` or `https`, a host and maybe a port, lowercase, nothing else, so
/// the same platform is always kept under the same name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Address(String);

impl Address {
    pub fn parse(text: &str) -> Result<Self, Refusal> {
        let trimmed = text.trim();
        let address = trimmed
            .strip_suffix('/')
            .unwrap_or(trimmed)
            .to_ascii_lowercase();
        let host = address
            .strip_prefix("https://")
            .or_else(|| address.strip_prefix("http://"))
            .unwrap_or_default();
        let clean = !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'));
        if clean {
            Ok(Self(address))
        } else {
            Err(Refusal::Address(text.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The host and maybe the port, without the scheme.
    pub fn host(&self) -> &str {
        self.0.split_once("://").map_or(&self.0, |(_, host)| host)
    }
}

impl fmt::Display for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// A credential: one line without spaces. Its `Debug` hides it.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential(String);

impl Credential {
    pub fn parse(text: &str) -> Result<Self, Refusal> {
        let credential = text.trim();
        let clean = !credential.is_empty()
            && credential.chars().count() <= CREDENTIAL_MAX_CHARS
            && !credential
                .chars()
                .any(|c| c.is_whitespace() || c.is_control());
        if clean {
            Ok(Self(credential.to_owned()))
        } else {
            Err(Refusal::Credential)
        }
    }

    pub fn expose(&self) -> &str {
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
    fn an_address_is_kept_in_one_spelling() {
        let address = Address::parse(" HTTP://127.0.0.1:8080/ ").unwrap();
        assert_eq!(address.as_str(), "http://127.0.0.1:8080");
        assert_eq!(address.host(), "127.0.0.1:8080");
        assert_eq!(
            Address::parse("https://xor.acme.example")
                .unwrap()
                .to_string(),
            "https://xor.acme.example"
        );
    }

    #[test]
    fn an_address_with_a_path_user_or_other_scheme_is_refused() {
        for text in [
            "",
            "xor.acme.example",
            "ftp://xor.acme.example",
            "https://",
            "https://xor.acme.example/api",
            "https://user@xor.acme.example",
            "https://xor.acme.example?x=1",
        ] {
            assert!(Address::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn a_credential_is_one_line_without_spaces_and_hidden_from_debug() {
        let credential = Credential::parse("  0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01\n").unwrap();
        assert_eq!(credential.expose(), "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01");
        assert_eq!(format!("{credential:?}"), "Credential(hidden)");
        for text in ["", "  ", "two words", &"x".repeat(257)] {
            assert_eq!(Credential::parse(text), Err(Refusal::Credential));
        }
    }
}
