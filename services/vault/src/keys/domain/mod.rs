//! A project's key pair for sealing, and what opening sealed bytes needs. The private key never
//! shows itself where it could be logged or printed.

use std::fmt;

use crate::ids::lowercase_uuid;

/// The bytes of an X25519 key, public or private, and of HPKE's encapsulated key.
pub const KEY_BYTES: usize = 32;

/// The id of a project's key, a UUID in lowercase.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyId(String);

impl KeyId {
    pub fn parse(text: &str) -> Option<Self> {
        lowercase_uuid(text).map(Self)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A public key that sealers seal for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKey([u8; KEY_BYTES]);

impl PublicKey {
    pub fn new(bytes: [u8; KEY_BYTES]) -> Self {
        Self(bytes)
    }

    /// `None` unless `bytes` is one key long.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        bytes.try_into().ok().map(Self)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// A private key, which only an open holds, and only until it ends.
pub struct PrivateKey(Vec<u8>);

impl PrivateKey {
    pub fn new(bytes: Vec<u8>) -> Self {
        Self(bytes)
    }

    /// The key itself, for the HPKE open that needs it and for the master key's wrapping.
    pub fn reveal(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Debug for PrivateKey {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PrivateKey(hidden)")
    }
}

/// A private key wrapped by the master key: the key service's ciphertext, which only that service
/// opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrapped(pub String);

/// A project's key as kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectKey {
    pub id: KeyId,
    pub public: PublicKey,
    pub wrapped: Wrapped,
}

/// Sealed bytes to open: the key they name, HPKE's encapsulated key and ciphertext, and the `info`
/// they must have been sealed with.
pub struct Sealing<'a> {
    pub key: &'a str,
    pub enc: &'a [u8],
    pub ciphertext: &'a [u8],
    pub info: &'a [u8],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_key_never_shows_itself() {
        let key = PrivateKey::new(vec![7; KEY_BYTES]);
        assert_eq!(format!("{key:?}"), "PrivateKey(hidden)");
    }

    #[test]
    fn a_public_key_is_one_key_long() {
        assert!(PublicKey::from_bytes(&[1; KEY_BYTES]).is_some());
        assert!(PublicKey::from_bytes(&[1; KEY_BYTES - 1]).is_none());
        assert!(PublicKey::from_bytes(&[1; KEY_BYTES + 1]).is_none());
    }

    #[test]
    fn a_key_id_is_a_uuid_in_lowercase() {
        let id = KeyId::parse("3C9A4F0E-1D2B-4E5F-8A6B-7C8D9E0F1A2B").unwrap();
        assert_eq!(id.as_str(), "3c9a4f0e-1d2b-4e5f-8a6b-7c8d9e0f1a2b");
        assert!(KeyId::parse("key-1").is_none());
    }
}
