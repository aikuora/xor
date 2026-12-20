//! A credential, which never shows itself where it could be logged or printed; the entry a sealed
//! credential fills in its project; and the checks a sealed credential passes before vault tries
//! to open it.

use std::fmt;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::{ISSUER_MAX_CHARS, Purpose, SEALED_FORMAT, SEALED_MAX_BYTES, Sealed, sealed_info};

use crate::ids::{ProjectId, lowercase_uuid};

/// HPKE's encapsulated key with X25519, in bytes.
const ENC_BYTES: usize = 32;
/// The shortest ciphertext: AES-128-GCM's 16-byte tag and one byte.
const CIPHERTEXT_MIN_BYTES: usize = 17;

/// A secret that opens a connector's external system, or an OIDC client's secret.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential(String);

impl Credential {
    /// A credential is never empty.
    pub fn new(secret: String) -> Option<Self> {
        (!secret.is_empty()).then_some(Self(secret))
    }

    /// The credential sealed bytes held, when it is text.
    pub fn opened(bytes: Vec<u8>) -> Option<Self> {
        String::from_utf8(bytes).ok().and_then(Self::new)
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

/// What a credential is for, and its name within its project: a connector's name, or an OIDC
/// provider's issuer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    purpose: Purpose,
    name: String,
}

impl Entry {
    /// `None` when `name` is empty, longer than an issuer may be, or holds whitespace or a control
    /// character.
    pub fn new(purpose: Purpose, name: &str) -> Option<Self> {
        let fits = !name.is_empty() && name.chars().count() <= ISSUER_MAX_CHARS;
        let plain = !name
            .chars()
            .any(|character| character.is_whitespace() || character.is_control());
        (fits && plain).then(|| Self {
            purpose,
            name: name.to_owned(),
        })
    }

    pub fn purpose(&self) -> Purpose {
        self.purpose
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Why a body is not a sealed credential vault may try to open.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotSealed {
    #[error("the sealed credential is over {SEALED_MAX_BYTES} bytes")]
    TooLarge,
    #[error("the body is not one sealed credential of the format")]
    NotTheFormat,
    #[error("the sealed credential's {0} is not valid")]
    Invalid(&'static str),
}

/// A sealed credential of the format, its bytes decoded, not opened yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Envelope {
    /// The id of the key it is sealed for, in lowercase.
    pub key: String,
    /// Its one-use ticket, in lowercase.
    pub ticket: String,
    pub enc: Vec<u8>,
    pub ciphertext: Vec<u8>,
}

/// Reads `body` as one sealed credential of the format, refusing anything else: a larger body, a
/// credential in clear, several at once, or parts that are not what the format says.
pub fn read(body: &[u8]) -> Result<Envelope, NotSealed> {
    if body.len() > SEALED_MAX_BYTES {
        return Err(NotSealed::TooLarge);
    }
    let sealed: Sealed = serde_json::from_slice(body).map_err(|_| NotSealed::NotTheFormat)?;
    Envelope::check(&sealed)
}

impl Envelope {
    pub fn check(sealed: &Sealed) -> Result<Self, NotSealed> {
        if sealed.format != SEALED_FORMAT {
            return Err(NotSealed::Invalid("format"));
        }
        let uuid = |text: &str, part| lowercase_uuid(text).ok_or(NotSealed::Invalid(part));
        let bytes = |text: &str, part, shortest: usize, longest: usize| {
            URL_SAFE_NO_PAD
                .decode(text)
                .ok()
                .filter(|bytes| (shortest..=longest).contains(&bytes.len()))
                .ok_or(NotSealed::Invalid(part))
        };
        Ok(Self {
            key: uuid(&sealed.key, "key")?,
            ticket: uuid(&sealed.ticket, "ticket")?,
            enc: bytes(&sealed.enc, "enc", ENC_BYTES, ENC_BYTES)?,
            ciphertext: bytes(
                &sealed.ciphertext,
                "ciphertext",
                CIPHERTEXT_MIN_BYTES,
                SEALED_MAX_BYTES,
            )?,
        })
    }

    /// The `info` these bytes open with only if they were sealed as `entry` of `project`.
    pub fn info(&self, project: &ProjectId, entry: &Entry) -> Vec<u8> {
        sealed_info(project.as_str(), entry.purpose, &entry.name, &self.ticket)
    }
}

#[cfg(test)]
mod tests;
