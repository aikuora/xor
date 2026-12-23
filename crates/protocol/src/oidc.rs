//! The wire types of the outbound requests contract's OIDC routes: what `conductor` asks `egress`
//! about one of a project's trusted providers, and the code exchange it asks `egress` to make with
//! the project's client secret, which only `egress` opens, or with a client assertion `conductor`
//! signed. The provider's key set and token response travel as the JSON objects the provider
//! answered.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::ToSchema;

/// The longest client id `conductor` may send.
pub const CLIENT_ID_MAX_CHARS: usize = 255;
/// The longest key id `conductor` may ask for.
pub const KID_MAX_CHARS: usize = 255;
/// The longest authorization code `conductor` may send.
pub const CODE_MAX_CHARS: usize = 2048;
/// The longest redirect URI `conductor` may send.
pub const REDIRECT_URI_MAX_CHARS: usize = 2048;
/// The shortest and the longest PKCE code verifier, as RFC 7636 bounds it.
pub const VERIFIER_MIN_CHARS: usize = 43;
pub const VERIFIER_MAX_CHARS: usize = 128;
/// The longest client assertion `conductor` may send.
pub const CLIENT_ASSERTION_MAX_CHARS: usize = 4096;

/// The issuer every example names.
const ISSUER: &str = "https://accounts.acme.example";

/// What `conductor` asks about one trusted provider: its issuer, and the key id a token named when
/// it is to be verified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"issuer": ISSUER}),
    json!({"issuer": ISSUER, "kid": "2026-12-key"})
))]
pub struct OidcProviderRequest {
    #[schema(min_length = 1, max_length = 255)]
    pub issuer: String,
    /// The key id an ID token named; a key set that lacks it is fetched again, at most once a
    /// minute per issuer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(min_length = 1, max_length = 255)]
    pub kid: Option<String>,
}

/// A trusted provider as `conductor` needs it: the key set to verify its ID tokens against, and,
/// for a provider a project admin may sign in through, where to send their browser and the token
/// endpoint a client assertion names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({
        "authorization_endpoint": "https://accounts.acme.example/authorize",
        "token_endpoint": "https://accounts.acme.example/token",
        "key_set": {"keys": [{
            "kty": "RSA",
            "kid": "2026-12-key",
            "use": "sig",
            "alg": "RS256",
            "n": "example-modulus",
            "e": "AQAB"
        }]}
    }),
    json!({"key_set": {"keys": [{"kty": "RSA", "kid": "keys-only", "n": "other-modulus", "e": "AQAB"}]}})
))]
pub struct OidcProvider {
    /// The provider's authorization endpoint, at its issuer's origin; absent for a provider
    /// `egress` believes only for its key set, which no project admin signs in through.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uri")]
    pub authorization_endpoint: Option<String>,
    /// The provider's token endpoint, as its discovery document names it, at its issuer's origin,
    /// which a client assertion names as its audience; absent when the authorization endpoint is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uri")]
    pub token_endpoint: Option<String>,
    /// The provider's JSON Web Key Set, as it published it.
    #[schema(value_type = Object)]
    pub key_set: Map<String, Value>,
}

/// A code exchange `conductor` asks for: the project whose client secret `egress` opens from
/// `vault`, the provider, the client id, what the sign-in's callback brought, the request
/// `conductor` signed for it, and, at a provider that takes one, the client assertion `conductor`
/// signed in place of the client secret.
// It never derives `Debug`, so its code and verifier cannot be printed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({
    "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
    "issuer": ISSUER,
    "client_id": "xor-console",
    "code": "example-authorization-code",
    "verifier": "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk",
    "redirect_uri": "https://xor.acme.example/v1/sign-in/callback",
    "request": crate::requests::OIDC_REQUEST_EXAMPLE
})))]
pub struct OidcTokenRequest {
    #[schema(format = "uuid")]
    pub project_id: String,
    #[schema(min_length = 1, max_length = 255)]
    pub issuer: String,
    #[schema(min_length = 1, max_length = 255)]
    pub client_id: String,
    #[schema(min_length = 1, max_length = 2048)]
    pub code: String,
    /// The PKCE code verifier the sign-in made.
    #[schema(min_length = 43, max_length = 128)]
    pub verifier: String,
    #[schema(min_length = 1, max_length = 2048, format = "uri")]
    pub redirect_uri: String,
    /// The request `conductor` signed for this exchange, whose claims name its project and issuer.
    #[schema(schema_with = crate::signed_request)]
    pub request: String,
    /// A client assertion (RFC 7523) `conductor` signed with the engine's own key for the
    /// provider's token endpoint, sent as `private_key_jwt` in place of a client secret, so
    /// `egress` asks `vault` nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(min_length = 1, max_length = 4096)]
    pub client_assertion: Option<String>,
}

/// The provider's token response, as it answered it.
// It never derives `Debug`, so its tokens cannot be printed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"response": {
    "access_token": "example-access-token",
    "token_type": "Bearer",
    "expires_in": 3600,
    "id_token": "example-id-token"
}})))]
pub struct OidcToken {
    #[schema(value_type = Object)]
    pub response: Map<String, Value>,
}
