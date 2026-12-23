//! The engine's client assertions (RFC 7523, `private_key_jwt`), the only way a client authenticates
//! at the token endpoint: `EdDSA`, signed by the engine's own key, whose public half is the file
//! `tools/keys` writes, with the engine's client id as `iss` and `sub`, this token endpoint as `aud`,
//! an expiry not past and no further off than an assertion lives, and a `jti` used once.

use std::collections::HashMap;
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use serde::Deserialize;

/// The fixed start of an Ed25519 public key's `SubjectPublicKeyInfo` (RFC 8410), before its 32
/// bytes.
const ED25519_SPKI: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];
const ED25519_PUBLIC_BYTES: usize = 32;
/// The furthest off an assertion's expiry may be: the engine's live 60 seconds, so a longer-lived
/// one is not taken.
const LIFETIME_MAX_SECONDS: i64 = 300;

/// The engine's public key file is not one key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("one line, an Ed25519 public key's SubjectPublicKeyInfo, in base64")]
pub struct EngineKeyError;

/// A refused assertion; it never says why, as the token endpoint answers only `invalid_client`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

#[derive(Deserialize)]
struct Claims {
    sub: String,
    jti: String,
    exp: i64,
}

/// The engine as the token endpoint knows it: its key, its client id, this token endpoint, and the
/// ids of the assertions already taken, each until it expires.
pub struct Engine {
    key: DecodingKey,
    client_id: String,
    audience: String,
    taken: Mutex<HashMap<String, i64>>,
}

impl Engine {
    /// The engine whose public key `text` holds, as `client_id`, asserting for `audience`.
    ///
    /// # Errors
    ///
    /// When `text` is not one Ed25519 public key in the form `tools/keys` writes.
    pub fn read(text: &str, client_id: &str, audience: &str) -> Result<Self, EngineKeyError> {
        let der = STANDARD.decode(text.trim()).map_err(|_| EngineKeyError)?;
        let raw = der
            .strip_prefix(ED25519_SPKI.as_slice())
            .filter(|raw| raw.len() == ED25519_PUBLIC_BYTES)
            .ok_or(EngineKeyError)?;
        let key = DecodingKey::from_ed_components(&URL_SAFE_NO_PAD.encode(raw))
            .map_err(|_| EngineKeyError)?;
        Ok(Self {
            key,
            client_id: client_id.to_owned(),
            audience: audience.to_owned(),
            taken: Mutex::default(),
        })
    }

    /// The engine's client id.
    pub fn client_id(&self) -> &str {
        &self.client_id
    }

    /// Takes `assertion` once, at `now`, in seconds since the Unix epoch.
    ///
    /// # Errors
    ///
    /// When it is not the engine's, for this token endpoint, live, or taken before.
    pub fn take(&self, assertion: &str, now: i64) -> Result<(), Refused> {
        let mut validation = Validation::new(Algorithm::EdDSA);
        validation.set_audience(&[&self.audience]);
        validation.set_issuer(&[&self.client_id]);
        validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
        validation.leeway = 0;
        let claims = decode::<Claims>(assertion, &self.key, &validation)
            .map_err(|_| Refused)?
            .claims;
        let live = claims.exp > now && claims.exp <= now + LIFETIME_MAX_SECONDS;
        if claims.sub != self.client_id || claims.jti.is_empty() || !live {
            return Err(Refused);
        }
        let mut taken = self.taken.lock().map_err(|_| Refused)?;
        taken.retain(|_, expires| *expires > now);
        if taken.insert(claims.jti, claims.exp).is_some() {
            return Err(Refused);
        }
        Ok(())
    }
}

#[cfg(test)]
pub mod testing {
    //! An engine key made for one test, and its assertions.

    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use jsonwebtoken::{Algorithm, EncodingKey, Header};
    use rcgen::{KeyPair, PKCS_ED25519, PublicKeyData as _};
    use serde_json::{Value, json};

    /// An engine's own key: what signs, and its public half as `tools/keys` writes it.
    pub struct EngineKey {
        signing: EncodingKey,
        pub public: String,
    }

    impl EngineKey {
        pub fn new() -> Self {
            let pair = KeyPair::generate_for(&PKCS_ED25519).unwrap();
            Self {
                signing: EncodingKey::from_ed_der(&pair.serialize_der()),
                public: format!("{}\n", STANDARD.encode(pair.subject_public_key_info())),
            }
        }

        /// `claims` signed as the engine signs an assertion.
        pub fn sign(&self, claims: &Value) -> String {
            let header = Header {
                typ: Some("JWT".to_owned()),
                ..Header::new(Algorithm::EdDSA)
            };
            jsonwebtoken::encode(&header, claims, &self.signing).unwrap()
        }

        /// An assertion as the engine makes it, of `client_id` for `audience`, at `now`.
        pub fn assertion(
            &self,
            (client_id, audience): (&str, &str),
            jti: &str,
            now: i64,
        ) -> String {
            self.sign(&json!({
                "iss": client_id, "sub": client_id, "aud": audience, "jti": jti,
                "iat": now, "exp": now + 60
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::json;

    use super::testing::EngineKey;
    use super::*;

    const CLIENT: &str = "xor";
    const TOKEN_ENDPOINT: &str = "http://localhost:4100/token";

    fn now() -> i64 {
        let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        i64::try_from(since.as_secs()).unwrap()
    }

    #[test]
    fn the_engines_assertion_is_taken_once() {
        let key = EngineKey::new();
        let engine = Engine::read(&key.public, CLIENT, TOKEN_ENDPOINT).unwrap();
        let now = now();
        let assertion = key.assertion((CLIENT, TOKEN_ENDPOINT), "one", now);
        assert_eq!(engine.take(&assertion, now), Ok(()));
        assert_eq!(engine.take(&assertion, now), Err(Refused), "replayed");
        let another = key.assertion((CLIENT, TOKEN_ENDPOINT), "two", now);
        assert_eq!(engine.take(&another, now), Ok(()));
    }

    #[test]
    fn an_assertion_of_another_key_client_audience_or_lifetime_is_refused() {
        let key = EngineKey::new();
        let engine = Engine::read(&key.public, CLIENT, TOKEN_ENDPOINT).unwrap();
        let now = now();
        let other = EngineKey::new().assertion((CLIENT, TOKEN_ENDPOINT), "a", now);
        let client = key.assertion(("xor-other", TOKEN_ENDPOINT), "b", now);
        let audience = key.assertion((CLIENT, "http://localhost:4100/other"), "c", now);
        let expired = key.assertion((CLIENT, TOKEN_ENDPOINT), "d", now - 120);
        let lasting = key.sign(&json!({
            "iss": CLIENT, "sub": CLIENT, "aud": TOKEN_ENDPOINT, "jti": "e", "exp": now + 3600
        }));
        let subject = key.sign(&json!({
            "iss": CLIENT, "sub": "someone", "aud": TOKEN_ENDPOINT, "jti": "f", "exp": now + 60
        }));
        let unnamed = key.sign(&json!({
            "iss": CLIENT, "sub": CLIENT, "aud": TOKEN_ENDPOINT, "jti": "", "exp": now + 60
        }));
        for refused in [other, client, audience, expired, lasting, subject, unnamed] {
            assert_eq!(engine.take(&refused, now), Err(Refused), "{refused}");
        }
    }

    #[test]
    fn the_engines_key_file_holds_one_ed25519_public_key() {
        let key = EngineKey::new();
        assert!(Engine::read(&key.public, CLIENT, TOKEN_ENDPOINT).is_ok());
        for refused in [
            "",
            "AAAA",
            &format!("{}{}", key.public.trim(), key.public.trim()),
        ] {
            assert_eq!(
                Engine::read(refused, CLIENT, TOKEN_ENDPOINT).err(),
                Some(EngineKeyError)
            );
        }
    }
}
