//! JSON Web Tokens with `jsonwebtoken` on aws-lc-rs, so conductor writes no token logic of its own:
//! the keys platform tokens are signed with, read from the operator's file, and the check of a
//! platform token and of a provider's ID token. Each check fixes its one algorithm, whatever a
//! header says, and checks the issuer and audience; expiry is left to the database's clock.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::jwk::{
    AlgorithmParameters, Jwk, JwkSet, KeyAlgorithm, PublicKeyUse, ThumbprintHash,
};
use jsonwebtoken::{
    Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, decode_header,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::super::domain::{PLATFORM_TOKEN_TYPE, PlatformClaims, ProviderClaims};
use super::super::ports::{IdTokens, Signer, Unsigned};

/// The most keys the file holds: the one that signs, and the one being retired.
const KEYS_MAX: usize = 2;
/// The claims every checked token must hold.
const REQUIRED: [&str; 4] = ["exp", "iss", "aud", "sub"];

/// Why the key file was refused; it never says more of what the file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("one or two lines, each an Ed25519 private key in PKCS#8, in base64")]
pub struct KeyFileError;

/// A key kept: its private half, which signs only while it is first, and its public half, which
/// checks and is published by its RFC 7638 thumbprint.
// It never derives `Debug`, so its private half cannot be printed.
struct Kept {
    signing: EncodingKey,
    checking: DecodingKey,
    public: Jwk,
    kid: String,
}

/// The keys of platform tokens, as the operator's file lists them: the first signs, and each one
/// checks and is published.
#[derive(Clone)]
pub struct TokenKeys {
    keys: Arc<Vec<Kept>>,
}

impl Kept {
    fn read(line: &str) -> Result<Self, KeyFileError> {
        let der = STANDARD.decode(line.trim()).map_err(|_| KeyFileError)?;
        let signing = EncodingKey::from_ed_der(&der);
        let mut public =
            Jwk::from_encoding_key(&signing, Algorithm::EdDSA).map_err(|_| KeyFileError)?;
        let kid = public
            .thumbprint(ThumbprintHash::SHA256)
            .map_err(|_| KeyFileError)?;
        public.common.public_key_use = Some(PublicKeyUse::Signature);
        public.common.key_algorithm = Some(KeyAlgorithm::EdDSA);
        public.common.key_id = Some(kid.clone());
        let checking = DecodingKey::from_jwk(&public).map_err(|_| KeyFileError)?;
        Ok(Self {
            signing,
            checking,
            public,
            kid,
        })
    }
}

impl TokenKeys {
    /// The keys `text` lists, one per line.
    ///
    /// # Errors
    ///
    /// When it holds no key or more than two, or a line is not an Ed25519 private key in PKCS#8,
    /// in base64.
    pub fn read(text: &str) -> Result<Self, KeyFileError> {
        let keys: Vec<Kept> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(Kept::read)
            .collect::<Result<_, _>>()?;
        if keys.is_empty() || keys.len() > KEYS_MAX {
            return Err(KeyFileError);
        }
        Ok(Self {
            keys: Arc::new(keys),
        })
    }

    fn kept(&self, kid: &str) -> Option<&Kept> {
        self.keys.iter().find(|key| key.kid == kid)
    }
}

/// A platform token's claims as they are written (RFC 9068).
#[derive(Serialize, Deserialize)]
struct Written {
    iss: String,
    aud: String,
    sub: String,
    client_id: String,
    jti: String,
    iat: i64,
    exp: i64,
}

/// A validation of only `algorithm`, of `issuer` and `audience`, leaving times to the database.
fn validation(algorithm: Algorithm, (issuer, audience): (&str, &str)) -> Validation {
    let mut validation = Validation::new(algorithm);
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[audience]);
    validation.set_required_spec_claims(&REQUIRED);
    validation.validate_exp = false;
    validation.validate_nbf = false;
    validation
}

impl Signer for TokenKeys {
    fn sign(&self, claims: &PlatformClaims) -> Result<String, Unsigned> {
        let key = self.keys.first().ok_or(Unsigned)?;
        let header = Header {
            typ: Some(PLATFORM_TOKEN_TYPE.to_owned()),
            kid: Some(key.kid.clone()),
            ..Header::new(Algorithm::EdDSA)
        };
        let written = Written {
            iss: claims.issuer.clone(),
            aud: claims.audience.clone(),
            sub: claims.subject.clone(),
            client_id: claims.client_id.clone(),
            jti: claims.id.clone(),
            iat: claims.issued,
            exp: claims.expires,
        };
        jsonwebtoken::encode(&header, &written, &key.signing).map_err(|_| Unsigned)
    }

    fn check(&self, token: &str, expected: (&str, &str)) -> Option<PlatformClaims> {
        let header = decode_header(token).ok()?;
        if header.typ.as_deref() != Some(PLATFORM_TOKEN_TYPE) {
            return None;
        }
        let key = self.kept(header.kid.as_deref()?)?;
        let read = decode::<Written>(
            token,
            &key.checking,
            &validation(Algorithm::EdDSA, expected),
        )
        .ok()?
        .claims;
        Some(PlatformClaims {
            issuer: read.iss,
            audience: read.aud,
            subject: read.sub,
            client_id: read.client_id,
            id: read.jti,
            issued: read.iat,
            expires: read.exp,
        })
    }

    fn published(&self) -> Value {
        let set = JwkSet {
            keys: self.keys.iter().map(|key| key.public.clone()).collect(),
        };
        serde_json::to_value(set).unwrap_or_default()
    }
}

/// A provider's audience: one value, or several.
#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Several(Vec<String>),
}

/// What is read of a provider's ID token, and nothing else.
#[derive(Deserialize)]
struct IdClaims {
    iss: String,
    sub: String,
    aud: Audience,
    azp: Option<String>,
    exp: i64,
    nbf: Option<i64>,
    iat: i64,
}

/// The RSA key of `key_set` whose key id is `kid`, read alone, so a key of another kind beside it
/// never refuses the set.
fn rsa_key(key_set: &Map<String, Value>, kid: &str) -> Option<DecodingKey> {
    let keys = key_set.get("keys")?.as_array()?;
    let named = keys
        .iter()
        .filter(|key| key.get("kid").and_then(Value::as_str) == Some(kid))
        .find_map(|key| serde_json::from_value::<Jwk>(key.clone()).ok())?;
    let signs = named
        .common
        .public_key_use
        .as_ref()
        .is_none_or(|used| *used == PublicKeyUse::Signature);
    match (&named.algorithm, signs) {
        (AlgorithmParameters::RSA(_), true) => DecodingKey::from_jwk(&named).ok(),
        _ => None,
    }
}

/// Providers' ID tokens, only RS256.
#[derive(Clone, Copy, Default)]
pub struct ProviderTokens;

impl IdTokens for ProviderTokens {
    fn key_id(&self, token: &str) -> Option<String> {
        let header = decode_header(token).ok()?;
        (header.alg == Algorithm::RS256)
            .then_some(header.kid)
            .flatten()
    }

    fn verify(
        &self,
        token: &str,
        key_set: &Map<String, Value>,
        expected: (&str, &str),
    ) -> Option<ProviderClaims> {
        let key = rsa_key(key_set, &self.key_id(token)?)?;
        let read = decode::<IdClaims>(token, &key, &validation(Algorithm::RS256, expected))
            .ok()?
            .claims;
        let audience = match read.aud {
            Audience::One(one) => vec![one],
            Audience::Several(several) => several,
        };
        Some(ProviderClaims {
            issuer: read.iss,
            subject: read.sub,
            audience,
            authorized_party: read.azp,
            expires: read.exp,
            not_before: read.nbf,
            issued: read.iat,
        })
    }
}

#[cfg(test)]
pub mod testing {
    //! Keys made at test time, never written anywhere.

    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
    use jsonwebtoken::{Algorithm, EncodingKey, Header};
    use rsa::RsaPrivateKey;
    use rsa::pkcs1::EncodeRsaPrivateKey;
    use rsa::rand_core::{OsRng, RngCore};
    use rsa::traits::PublicKeyParts;
    use serde_json::{Value, json};

    use super::TokenKeys;

    const RSA_BITS: usize = 2048;

    /// The fixed start of an Ed25519 private key in PKCS#8 (RFC 8410), before its 32 bytes.
    const PKCS8_ED25519: [u8; 16] = [
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];

    /// A line of the key file: a fresh Ed25519 private key in PKCS#8, in base64.
    pub fn key_line() -> String {
        let mut der = PKCS8_ED25519.to_vec();
        let mut seed = [0_u8; 32];
        OsRng.fill_bytes(&mut seed);
        der.extend_from_slice(&seed);
        STANDARD.encode(der)
    }

    /// The keys of `lines`, as a key file lists them.
    pub fn keys(lines: &[&str]) -> TokenKeys {
        TokenKeys::read(&lines.join("\n")).unwrap()
    }

    /// An RSA key a fake provider signs its ID tokens with, made for one test: its public half as
    /// a JWK, and its key id.
    pub struct ProviderKey {
        signing: EncodingKey,
        pub public: Value,
        pub kid: String,
    }

    impl ProviderKey {
        pub fn new(kid: &str) -> Self {
            let private = RsaPrivateKey::new(&mut OsRng, RSA_BITS).unwrap();
            let der = private.to_pkcs1_der().unwrap();
            let number = |bytes: Vec<u8>| URL_SAFE_NO_PAD.encode(bytes);
            let public = json!({
                "kty": "RSA", "use": "sig", "alg": "RS256", "kid": kid,
                "n": number(private.n().to_bytes_be()),
                "e": number(private.e().to_bytes_be()),
            });
            Self {
                signing: EncodingKey::from_rsa_der(der.as_bytes()),
                public,
                kid: kid.to_owned(),
            }
        }

        /// `claims` signed with RS256 under this key's id.
        pub fn sign(&self, claims: &Value) -> String {
            self.sign_as(Algorithm::RS256, claims)
        }

        /// `claims` signed with `algorithm`, one of RSA's, under this key's id.
        pub fn sign_as(&self, algorithm: Algorithm, claims: &Value) -> String {
            let header = Header {
                kid: Some(self.kid.clone()),
                ..Header::new(algorithm)
            };
            jsonwebtoken::encode(&header, claims, &self.signing).unwrap()
        }
    }
}

#[cfg(test)]
mod tests;
