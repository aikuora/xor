//! The key the issuer signs ID tokens with: one RSA 2048 key made at each start and never written,
//! so a restart rotates it. rcgen makes it in PKCS#8, and jsonwebtoken, which reads no PEM here,
//! signs RS256 only with PKCS#1, so the PKCS#1 key is read out of the PKCS#8 one: its last element,
//! an OCTET STRING (RFC 5208, section 5).

use jsonwebtoken::jwk::{Jwk, JwkSet, KeyAlgorithm, PublicKeyUse, ThumbprintHash};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use rcgen::{KeyPair, PKCS_RSA_SHA256};
use serde::Serialize;

const SEQUENCE: u8 = 0x30;
const OCTET_STRING: u8 = 0x04;
/// The most bytes a DER length takes here: a key's elements are far below 4 GiB.
const LENGTH_BYTES_MAX: usize = 4;

/// Why no signing key could be made.
#[derive(Debug, thiserror::Error)]
pub enum SigningError {
    #[error("no RSA key could be made: {0}")]
    Generated(#[from] rcgen::Error),
    #[error("the PKCS#8 key holds no PKCS#1 key as its last element")]
    Unwrapped,
    #[error("jsonwebtoken refused the key: {0}")]
    Refused(#[from] jsonwebtoken::errors::Error),
}

/// The signing key, and its public half as a JWK named by its RFC 7638 thumbprint.
pub struct Signing {
    key: EncodingKey,
    public: Jwk,
}

impl Signing {
    /// A new key, kept in memory only.
    ///
    /// # Errors
    ///
    /// When no key can be made or read.
    pub fn new() -> Result<Self, SigningError> {
        let pair = KeyPair::generate_for(&PKCS_RSA_SHA256)?;
        let pkcs8 = pair.serialize_der();
        let pkcs1 = pkcs1_of(&pkcs8).ok_or(SigningError::Unwrapped)?;
        let key = EncodingKey::from_rsa_der(pkcs1);
        let mut public = Jwk::from_encoding_key(&key, Algorithm::RS256)?;
        public.common.key_id = Some(public.thumbprint(ThumbprintHash::SHA256)?);
        public.common.key_algorithm = Some(KeyAlgorithm::RS256);
        public.common.public_key_use = Some(PublicKeyUse::Signature);
        Ok(Self { key, public })
    }

    /// The key set it publishes: its one key.
    pub fn key_set(&self) -> JwkSet {
        JwkSet {
            keys: vec![self.public.clone()],
        }
    }

    /// `claims` signed RS256, naming its key by its id.
    ///
    /// # Errors
    ///
    /// When jsonwebtoken cannot sign them.
    pub fn sign(&self, claims: &impl Serialize) -> Result<String, SigningError> {
        let header = Header {
            kid: self.public.common.key_id.clone(),
            ..Header::new(Algorithm::RS256)
        };
        Ok(jsonwebtoken::encode(&header, claims, &self.key)?)
    }
}

/// The DER element at the start of `bytes`: its tag, its contents and what follows it.
fn element(bytes: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = bytes.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (length, rest) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let count = usize::from(first & 0x7f);
        if count == 0 || count > LENGTH_BYTES_MAX || rest.len() < count {
            return None;
        }
        let (digits, rest) = rest.split_at(count);
        let length = digits
            .iter()
            .fold(0, |length, &digit| (length << 8) | usize::from(digit));
        (length, rest)
    };
    if rest.len() < length {
        return None;
    }
    let (contents, after) = rest.split_at(length);
    Some((tag, contents, after))
}

/// The PKCS#1 `RSAPrivateKey` that the PKCS#8 `PrivateKeyInfo` `pkcs8` holds as its last element,
/// an OCTET STRING; `None` for anything else.
fn pkcs1_of(pkcs8: &[u8]) -> Option<&[u8]> {
    let (SEQUENCE, mut inner, []) = element(pkcs8)? else {
        return None;
    };
    let mut last = None;
    while !inner.is_empty() {
        let (tag, contents, after) = element(inner)?;
        last = Some((tag, contents));
        inner = after;
    }
    match last {
        Some((OCTET_STRING, key)) => Some(key),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use jsonwebtoken::{DecodingKey, Validation, decode, decode_header};
    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn its_tokens_verify_with_the_key_it_publishes() {
        let signing = Signing::new().unwrap();
        let token = signing
            .sign(&json!({"sub": "ada", "exp": 4_102_444_800_u64}))
            .unwrap();
        let header = decode_header(&token).unwrap();
        let published = &signing.key_set().keys[0];
        assert_eq!(header.kid, published.common.key_id);
        let mut validation = Validation::new(Algorithm::RS256);
        validation.validate_aud = false;
        let key = DecodingKey::from_jwk(published).unwrap();
        let claims = decode::<Value>(&token, &key, &validation).unwrap().claims;
        assert_eq!(claims["sub"], "ada");
        let kid = published.thumbprint(ThumbprintHash::SHA256).unwrap();
        assert_eq!(published.common.key_id.as_deref(), Some(kid.as_str()));
    }

    #[test]
    fn each_start_makes_another_key() {
        let kid = |signing: &Signing| signing.key_set().keys[0].common.key_id.clone();
        assert_ne!(kid(&Signing::new().unwrap()), kid(&Signing::new().unwrap()));
    }

    #[test]
    fn the_pkcs1_key_is_the_pkcs8_keys_last_octet_string() {
        // SEQUENCE { INTEGER 0, SEQUENCE { NULL }, OCTET STRING { 01 02 } }
        let wrapped = [
            0x30, 0x0b, 0x02, 0x01, 0x00, 0x30, 0x02, 0x05, 0x00, 0x04, 0x02, 0x01, 0x02,
        ];
        assert_eq!(pkcs1_of(&wrapped), Some([0x01, 0x02].as_slice()));
        // The same with a long-form length.
        let long = [
            0x30, 0x81, 0x0b, 0x02, 0x01, 0x00, 0x30, 0x02, 0x05, 0x00, 0x04, 0x02, 0x01, 0x02,
        ];
        assert_eq!(pkcs1_of(&long), Some([0x01, 0x02].as_slice()));
        let refused: [&[u8]; 5] = [
            // Its last element is no OCTET STRING.
            &[0x30, 0x05, 0x04, 0x01, 0x01, 0x02, 0x00],
            // Truncated.
            &wrapped[..wrapped.len() - 1],
            // Not a SEQUENCE.
            &[0x31, 0x03, 0x04, 0x01, 0x01],
            // Bytes after it.
            &[0x30, 0x03, 0x04, 0x01, 0x01, 0x00],
            // A length of no bytes.
            &[0x30, 0x80],
        ];
        for bytes in refused {
            assert_eq!(pkcs1_of(bytes), None, "{bytes:02x?}");
        }
    }
}
