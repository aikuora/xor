//! Signing a request and checking one, with `jsonwebtoken` on aws-lc-rs, so no unit writes its own:
//! `conductor` signs with the first key its file lists and checks with each; `egress` and `vault`
//! check with the public halves theirs list. A check fixes `EdDSA` whatever the header says, and every
//! failure is the same refusal, so a refusal tells nothing of which check failed.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::Read as _;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use jsonwebtoken::jwk::{
    AlgorithmParameters, CommonParameters, EllipticCurve, Jwk, OctetKeyPairParameters,
    OctetKeyPairType, ThumbprintHash,
};
use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, decode_header,
};

use crate::{
    Purpose, REQUEST_LEEWAY_SECONDS, REQUEST_LIFETIME_SECONDS, REQUEST_TYPE, RequestClaims,
    RequestPurpose,
};

/// The most keys a file holds: the one that signs, or is newest, and the one being retired.
const KEYS_MAX: usize = 2;
/// The fixed start of an Ed25519 public key's `SubjectPublicKeyInfo` (RFC 8410), before its 32 bytes.
const SPKI_ED25519: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
/// The bytes of an Ed25519 public key.
const PUBLIC_KEY_BYTES: usize = 32;

/// Why a key file was refused; it never says more of what the file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum KeyFileError {
    #[error("one or two lines, each an Ed25519 private key in PKCS#8, in base64")]
    Private,
    #[error("one or two lines, each an Ed25519 public key's SubjectPublicKeyInfo, in base64")]
    Public,
}

/// A request could not be signed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the request could not be signed")]
pub struct Unsigned;

/// A request was refused: not one `conductor` signed with a key the unit knows, of this purpose,
/// within its time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("refused: not a valid signed request for this purpose")]
pub struct Refused;

/// A public key a request is checked with, by its RFC 7638 thumbprint.
#[derive(Clone)]
struct Checking {
    kid: String,
    key: DecodingKey,
}

impl Checking {
    fn of(public: &Jwk) -> Option<Self> {
        Some(Self {
            kid: public.thumbprint(ThumbprintHash::SHA256).ok()?,
            key: DecodingKey::from_jwk(public).ok()?,
        })
    }
}

/// The public keys a unit checks requests with, as its file lists them.
#[derive(Clone)]
pub struct RequestCheckers {
    keys: Arc<Vec<Checking>>,
}

/// The lines of a key file that hold something, one key each.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}

/// `keys`, one or two of them.
fn within<T>(keys: Vec<T>, refused: KeyFileError) -> Result<Vec<T>, KeyFileError> {
    if keys.is_empty() || keys.len() > KEYS_MAX {
        return Err(refused);
    }
    Ok(keys)
}

/// The public key whose `SubjectPublicKeyInfo` `line` holds in base64, as a JWK.
fn public_key(line: &str) -> Option<Jwk> {
    let der = STANDARD.decode(line).ok()?;
    let raw = der.strip_prefix(SPKI_ED25519.as_slice())?;
    (raw.len() == PUBLIC_KEY_BYTES).then(|| Jwk {
        common: CommonParameters::default(),
        algorithm: AlgorithmParameters::OctetKeyPair(OctetKeyPairParameters {
            key_type: OctetKeyPairType::OctetKeyPair,
            curve: EllipticCurve::Ed25519,
            x: URL_SAFE_NO_PAD.encode(raw),
        }),
    })
}

impl RequestCheckers {
    /// The public keys `text` lists, one `SubjectPublicKeyInfo` in base64 per line.
    ///
    /// # Errors
    ///
    /// When it holds no key or more than two, or a line is not an Ed25519 public key.
    pub fn read(text: &str) -> Result<Self, KeyFileError> {
        let keys = lines(text)
            .map(|line| public_key(line).as_ref().and_then(Checking::of))
            .collect::<Option<Vec<_>>>()
            .ok_or(KeyFileError::Public)?;
        Ok(Self {
            keys: Arc::new(within(keys, KeyFileError::Public)?),
        })
    }

    /// The claims of `token` when it is a request `conductor` signed with one of these keys, for
    /// `purpose`, at `now`, as `check_any` checks it.
    ///
    /// # Errors
    ///
    /// When `check_any` refuses it, or it is for another purpose.
    pub fn check(&self, token: &str, purpose: Purpose, now: i64) -> Result<RequestClaims, Refused> {
        self.check_any(token, now).and_then(|claims| {
            (claims.purpose.purpose() == purpose)
                .then_some(claims)
                .ok_or(Refused)
        })
    }

    /// The claims of `token` when it is a request `conductor` signed with one of these keys, for
    /// any purpose, at `now`, in seconds since the Unix epoch. In this order, each failure the same
    /// refusal: its `typ` is a request's and its `kid` names one of these keys, whatever its `alg`
    /// says, `EdDSA` being the one taken; its signature checks; and it was issued no later than
    /// `now` and expires no earlier, each within the leeway, and lives no longer than a request
    /// does. Only a route that serves every purpose, as `vault`'s does, takes its purpose from it.
    ///
    /// # Errors
    ///
    /// When any of that does not hold.
    pub fn check_any(&self, token: &str, now: i64) -> Result<RequestClaims, Refused> {
        let header = decode_header(token).map_err(|_| Refused)?;
        if header.typ.as_deref() != Some(REQUEST_TYPE) {
            return Err(Refused);
        }
        let kid = header.kid.as_deref().ok_or(Refused)?;
        let key = self.keys.iter().find(|key| key.kid == kid).ok_or(Refused)?;
        let claims = decode::<RequestClaims>(token, &key.key, &only_eddsa())
            .map_err(|_| Refused)?
            .claims;
        let timely = claims.iat <= now + REQUEST_LEEWAY_SECONDS
            && claims.exp >= now - REQUEST_LEEWAY_SECONDS
            && claims.exp - claims.iat <= REQUEST_LIFETIME_SECONDS;
        timely.then_some(claims).ok_or(Refused)
    }
}

/// A validation of `EdDSA` alone, leaving every claim to `check`, which reads them typed.
fn only_eddsa() -> Validation {
    let mut validation = Validation::new(Algorithm::EdDSA);
    validation.required_spec_claims = HashSet::new();
    validation.validate_exp = false;
    validation.validate_nbf = false;
    validation.validate_aud = false;
    validation
}

/// The key a request is signed with, by its RFC 7638 thumbprint.
// It never derives `Debug`, so its private half cannot be printed.
struct Signing {
    kid: String,
    key: EncodingKey,
}

/// `conductor`'s request keys, as its file lists them: the first signs, and each checks.
#[derive(Clone)]
pub struct RequestKeys {
    signing: Arc<Signing>,
    checkers: RequestCheckers,
}

/// The key whose PKCS#8 `line` holds in base64, and its public half as a key that checks.
fn private_key(line: &str) -> Option<(Signing, Checking)> {
    let der = STANDARD.decode(line).ok()?;
    let key = EncodingKey::from_ed_der(&der);
    let public = Jwk::from_encoding_key(&key, Algorithm::EdDSA).ok()?;
    let checking = Checking::of(&public)?;
    let signing = Signing {
        kid: checking.kid.clone(),
        key,
    };
    Some((signing, checking))
}

impl RequestKeys {
    /// The keys `text` lists, one Ed25519 private key in PKCS#8, in base64, per line.
    ///
    /// # Errors
    ///
    /// When it holds no key or more than two, or a line is not an Ed25519 private key.
    pub fn read(text: &str) -> Result<Self, KeyFileError> {
        let read = lines(text)
            .map(private_key)
            .collect::<Option<Vec<_>>>()
            .ok_or(KeyFileError::Private)?;
        let (signing, checking): (Vec<Signing>, Vec<Checking>) =
            within(read, KeyFileError::Private)?.into_iter().unzip();
        let first = signing.into_iter().next().ok_or(KeyFileError::Private)?;
        Ok(Self {
            signing: Arc::new(first),
            checkers: RequestCheckers {
                keys: Arc::new(checking),
            },
        })
    }

    /// A new request for `project_id` and `purpose`, issued at `now`, in seconds since the Unix
    /// epoch, under a random id of its own, signed with the first key.
    ///
    /// # Errors
    ///
    /// When no random id can be drawn or the key cannot sign.
    pub fn issue(
        &self,
        project_id: &str,
        purpose: RequestPurpose,
        now: i64,
    ) -> Result<String, Unsigned> {
        let claims = RequestClaims {
            jti: random_uuid()?,
            iat: now,
            exp: now + REQUEST_LIFETIME_SECONDS,
            project_id: project_id.to_owned(),
            purpose,
        };
        self.sign(&claims)
    }

    /// `claims` signed with the first key, under its key id and a request's `typ`.
    ///
    /// # Errors
    ///
    /// When the key cannot sign.
    pub fn sign(&self, claims: &RequestClaims) -> Result<String, Unsigned> {
        let header = Header {
            typ: Some(REQUEST_TYPE.to_owned()),
            kid: Some(self.signing.kid.clone()),
            ..Header::new(Algorithm::EdDSA)
        };
        jsonwebtoken::encode(&header, claims, &self.signing.key).map_err(|_| Unsigned)
    }

    /// The public halves of every key, which check requests as `egress` and `vault` do.
    #[must_use]
    pub fn checkers(&self) -> &RequestCheckers {
        &self.checkers
    }
}

/// Now, in seconds since the Unix epoch, as every unit checks a request; a clock set before the
/// epoch reads as the epoch, at which every request is refused as expired.
#[must_use]
pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        })
}

/// `N` random bytes from the system's random source, since no random-number library is agreed.
fn random<const N: usize>() -> Result<[u8; N], Unsigned> {
    let mut bytes = [0u8; N];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut source| source.read_exact(&mut bytes))
        .map_err(|_| Unsigned)?;
    Ok(bytes)
}

/// A random UUID (RFC 9562, version 4).
fn random_uuid() -> Result<String, Unsigned> {
    let mut bytes = random::<16>()?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut uuid = String::with_capacity(36);
    for (at, byte) in bytes.iter().enumerate() {
        if matches!(at, 4 | 6 | 8 | 10) {
            uuid.push('-');
        }
        write!(uuid, "{byte:02x}").map_err(|_| Unsigned)?;
    }
    Ok(uuid)
}

/// Keys for the tests of the units that sign and check requests.
#[cfg(any(test, feature = "testing"))]
pub mod testing {
    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
    use jsonwebtoken::jwk::{AlgorithmParameters, Jwk};
    use jsonwebtoken::{Algorithm, EncodingKey};

    use super::{KeyFileError, SPKI_ED25519, Unsigned, random};

    /// The fixed start of an Ed25519 private key in PKCS#8, before its 32-byte seed.
    const PKCS8_ED25519: [u8; 16] = [
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];

    /// The private key of `seed`, one line of a request key file.
    #[must_use]
    pub fn seeded_line(seed: &[u8; 32]) -> String {
        STANDARD.encode([PKCS8_ED25519.as_slice(), seed.as_slice()].concat())
    }

    /// A new Ed25519 private key, one line of a request key file.
    ///
    /// # Errors
    ///
    /// When the system has no random source.
    pub fn key_line() -> Result<String, Unsigned> {
        Ok(seeded_line(&random::<32>()?))
    }

    /// The public half of `key_line`, one line of a request public key file.
    ///
    /// # Errors
    ///
    /// When `key_line` is not an Ed25519 private key in PKCS#8, in base64.
    pub fn public_line(key_line: &str) -> Result<String, KeyFileError> {
        let der = STANDARD
            .decode(key_line)
            .map_err(|_| KeyFileError::Private)?;
        let key = EncodingKey::from_ed_der(&der);
        let public =
            Jwk::from_encoding_key(&key, Algorithm::EdDSA).map_err(|_| KeyFileError::Private)?;
        let AlgorithmParameters::OctetKeyPair(pair) = public.algorithm else {
            return Err(KeyFileError::Private);
        };
        let raw = URL_SAFE_NO_PAD
            .decode(pair.x)
            .map_err(|_| KeyFileError::Private)?;
        Ok(STANDARD.encode([SPKI_ED25519.as_slice(), raw.as_slice()].concat()))
    }
}

#[cfg(test)]
mod tests;
