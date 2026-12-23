//! The wire types of the credential contract: a project's public key, which `conductor` reads to
//! hand to whoever seals, what `egress` asks `vault` for, a signed request, and the credential
//! `vault` answers.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::requests::{MODEL_REQUEST_EXAMPLE, OIDC_REQUEST_EXAMPLE};
use crate::{ProviderKind, SIGNED_REQUEST_EXAMPLE, signed_request};

/// The longest issuer a request for an OIDC client secret may name.
pub const ISSUER_MAX_CHARS: usize = 255;
/// The longest name a declared model provider may have.
pub const PROVIDER_NAME_MAX_CHARS: usize = 64;

/// A model provider a project declares: its name, unique in the project, and the API it speaks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"name": "anthropic", "kind": "anthropic"})))]
pub struct ModelProvider {
    #[schema(min_length = 1, max_length = 64)]
    pub name: String,
    pub kind: ProviderKind,
}

/// What `egress` asks `vault` for: the request `conductor` signed, whose claims alone name the
/// purpose and the credential, a call's connector, a project's OIDC client secret for a code
/// exchange with one of its providers, or the key of one of its declared model providers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"request": SIGNED_REQUEST_EXAMPLE}),
    json!({"request": MODEL_REQUEST_EXAMPLE}),
    json!({"request": OIDC_REQUEST_EXAMPLE})
))]
pub struct CredentialRequest {
    #[schema(schema_with = signed_request)]
    pub request: String,
}

/// A credential: a connector's, an OIDC client's or a model provider's key.
// It never derives `Debug`, so it cannot be printed whole.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"secret": "example-credential"})))]
pub struct Credential {
    #[schema(min_length = 1)]
    pub secret: String,
}

/// A project's public key for sealing, and its id, which a sealed credential names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({
    "key": "00000000-0000-4000-8000-000000000001",
    "public_key": "Hq0b6M6eN0UOm3S5Gm5xP3yE0y3Q4bFq9mZ8wK1c2Dk"
})))]
pub struct ProjectKey {
    #[schema(format = "uuid")]
    pub key: String,
    /// The X25519 public key: 32 bytes, unpadded base64url.
    #[schema(pattern = "^[A-Za-z0-9_-]{43}$")]
    pub public_key: String,
}
