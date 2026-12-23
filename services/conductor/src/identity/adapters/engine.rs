//! The engine's own key: a dedicated Ed25519 key, apart from the token keys and never rotated with
//! them, read from the operator's file of exactly one key. It signs the client assertions a sign-in
//! at the team issuer authenticates with (RFC 7523), and the operation API answers its public half,
//! which the team issuer registers once.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use jsonwebtoken::jwk::AlgorithmParameters;
use jsonwebtoken::{Algorithm, Header};
use openidconnect::CsrfToken;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{PlatformError, internal};
use crate::platform::Platform;
use crate::tenancy::operating;

use super::super::ports::Unsigned;
use super::jwt::Kept;
use super::tokens::{ed25519, eddsa, okp, signature};

/// How long a client assertion is valid, in seconds: a code exchange sends it at once.
pub const ASSERTION_SECONDS: i64 = 60;
/// A client assertion's `typ`, which neither a platform nor a governance token has.
const ASSERTION_TYPE: &str = "JWT";

/// Why the engine's key file was refused; it never says more of what the file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("exactly one line, an Ed25519 private key in PKCS#8, in base64")]
pub struct EngineKeyError;

/// The engine's own key, as the operator's file holds it.
#[derive(Clone)]
pub struct EngineKey {
    kept: Arc<Kept>,
}

/// A client assertion's claims (RFC 7523, section 3).
#[derive(Serialize)]
struct Assertion<'a> {
    iss: &'a str,
    sub: &'a str,
    aud: &'a str,
    jti: String,
    iat: i64,
    exp: i64,
}

impl EngineKey {
    /// The one key `text` holds.
    ///
    /// # Errors
    ///
    /// When it holds no key or more than one, or its line is not an Ed25519 private key in
    /// PKCS#8, in base64.
    pub fn read(text: &str) -> Result<Self, EngineKeyError> {
        let lines: Vec<&str> = text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        let [line] = lines.as_slice() else {
            return Err(EngineKeyError);
        };
        let kept = Kept::read(line).map_err(|_| EngineKeyError)?;
        Ok(Self {
            kept: Arc::new(kept),
        })
    }

    /// Its RFC 7638 thumbprint, the `kid` of every assertion it signs.
    pub fn kid(&self) -> &str {
        &self.kept.kid
    }

    /// A client assertion of the client `client_id` for the token endpoint `audience`, issued at
    /// `now`, in seconds since the Unix epoch, under a random id of its own, valid for
    /// `ASSERTION_SECONDS`.
    pub fn assertion(&self, client_id: &str, audience: &str, now: i64) -> Result<String, Unsigned> {
        let header = Header {
            typ: Some(ASSERTION_TYPE.to_owned()),
            kid: Some(self.kept.kid.clone()),
            ..Header::new(Algorithm::EdDSA)
        };
        let claims = Assertion {
            iss: client_id,
            sub: client_id,
            aud: audience,
            jti: CsrfToken::new_random().secret().clone(),
            iat: now,
            exp: now + ASSERTION_SECONDS,
        };
        jsonwebtoken::encode(&header, &claims, &self.kept.signing).map_err(|_| Unsigned)
    }

    /// Its public half, as a JWK named by its thumbprint.
    fn published(&self) -> Option<EngineKeyBody> {
        let AlgorithmParameters::OctetKeyPair(pair) = &self.kept.public.algorithm else {
            return None;
        };
        Some(EngineKeyBody {
            kid: self.kid().to_owned(),
            x: pair.x.clone(),
            kty: "OKP".to_owned(),
            alg: "EdDSA".to_owned(),
            crv: "Ed25519".to_owned(),
            key_use: "sig".to_owned(),
        })
    }
}

/// The engine's own public key (RFC 8037), named by its RFC 7638 thumbprint: what checks the client
/// assertions the engine signs at the team issuer. It is no key of platform or governance tokens.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = EngineKey, examples(json!({
    "kid": "kPrK_qmxVWaYVA9wwBF6Iuo3vVzz7TxHCTwXBygrS4k",
    "x": "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo",
    "kty": "OKP", "alg": "EdDSA", "crv": "Ed25519", "use": "sig"
})))]
pub struct EngineKeyBody {
    /// Its RFC 7638 thumbprint, the `kid` of every assertion it signs.
    pub kid: String,
    pub x: String,
    #[schema(schema_with = okp)]
    pub kty: String,
    #[schema(schema_with = eddsa)]
    pub alg: String,
    #[schema(schema_with = ed25519)]
    pub crv: String,
    #[serde(rename = "use")]
    #[schema(schema_with = signature)]
    pub key_use: String,
}

/// The operation API's route of the engine's own key.
pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new().routes(routes!(engine_key_handler))
}

/// The engine's own public key, which the team issuer registers to check the engine's client
/// assertions.
#[utoipa::path(
    get,
    path = "/v1/engine/key",
    operation_id = "readEngineKey",
    security(("operator" = [])),
    responses(
        (status = 200, description = "The engine's own public key, the same at every start until the operator replaces its file.", body = EngineKeyBody),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
    ),
)]
async fn engine_key_handler(State(platform): State<Platform>, headers: HeaderMap) -> Response {
    if let Err(refused) = operating(&platform, &headers).await {
        return refused;
    }
    platform
        .engine
        .published()
        .map_or_else(internal, |key| Json(key).into_response())
}

#[cfg(test)]
mod tests {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use jsonwebtoken::jwk::Jwk;
    use jsonwebtoken::{DecodingKey, Validation, decode, decode_header};
    use serde_json::Value;

    use super::*;
    use crate::http::contract::round_trips;

    fn engine() -> EngineKey {
        EngineKey::read(&protocol::testing::key_line().unwrap()).unwrap()
    }

    #[test]
    fn the_file_holds_exactly_one_key() {
        let line = protocol::testing::key_line().unwrap();
        assert!(EngineKey::read(&format!("\n{line}\n\n")).is_ok());
        let other = protocol::testing::key_line().unwrap();
        for refused in [String::new(), format!("{line}\n{other}"), "AAAA".to_owned()] {
            assert_eq!(EngineKey::read(&refused).err(), Some(EngineKeyError));
        }
    }

    #[test]
    fn an_assertion_is_eddsa_for_the_client_and_token_endpoint_for_sixty_seconds() {
        let engine = engine();
        let token = engine
            .assertion("xor", "https://team.acme.example/token", 1_000)
            .unwrap();
        let header = decode_header(&token).unwrap();
        assert_eq!(
            (header.alg, header.typ.as_deref(), header.kid.as_deref()),
            (Algorithm::EdDSA, Some("JWT"), Some(engine.kid()))
        );
        let public: Jwk =
            serde_json::from_value(serde_json::to_value(engine.published().unwrap()).unwrap())
                .unwrap();
        let mut validation = Validation::new(Algorithm::EdDSA);
        validation.set_audience(&["https://team.acme.example/token"]);
        validation.validate_exp = false;
        let claims = decode::<Value>(
            &token,
            &DecodingKey::from_jwk(&public).unwrap(),
            &validation,
        )
        .unwrap()
        .claims;
        assert_eq!(
            (claims["iss"].as_str(), claims["sub"].as_str()),
            (Some("xor"), Some("xor"))
        );
        assert_eq!(
            claims["exp"].as_i64().unwrap() - claims["iat"].as_i64().unwrap(),
            60
        );
        let jti = claims["jti"].as_str().unwrap();
        assert!(URL_SAFE_NO_PAD.decode(jti).unwrap().len() >= 16);
        let again = engine
            .assertion("xor", "https://team.acme.example/token", 1_000)
            .unwrap();
        assert_ne!(again, token, "each one has its own id");
    }

    #[test]
    fn its_public_half_is_named_by_its_thumbprint_and_holds_no_private_part() {
        let engine = engine();
        let published = serde_json::to_value(engine.published().unwrap()).unwrap();
        assert!(published.get("d").is_none());
        let public: Jwk = serde_json::from_value(published).unwrap();
        let thumbprint = public
            .thumbprint(jsonwebtoken::jwk::ThumbprintHash::SHA256)
            .unwrap();
        assert_eq!(thumbprint, engine.kid());
    }

    #[test]
    fn its_body_matches_the_operation_contract() {
        round_trips::<EngineKeyBody>("external/operation.openapi.json", "EngineKey");
    }
}
