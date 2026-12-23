//! The bodies of a governance client's routes: the trade of a one-time code, the governance token
//! it trades for, the trade's refusal, the token's person, and its sign-out.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

fn codes() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["authorization_code"])
}

fn bearer_types() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["Bearer"])
}

fn invalid_grant() -> utoipa::openapi::schema::Object {
    protocol::one_of(&["invalid_grant"])
}

/// The trade of a sign-in's one-time code (RFC 6749, section 4.1.3), with the verifier of its
/// challenge (RFC 7636, section 4.5), and nothing else.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = CodeTrade, examples(json!({
    "grant_type": "authorization_code",
    "code": "Zk3pV0b8Jq1cX2mY7tR4wL9sN6dE5aH0uI3oP8gF2kA",
    "redirect_uri": "http://127.0.0.1:53114/callback",
    "client_id": "xor-cli",
    "code_verifier": "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
})))]
pub struct CodeTradeBody {
    #[schema(schema_with = codes)]
    pub grant_type: String,
    #[schema(min_length = 1)]
    pub code: String,
    /// The redirect address the code was sent to, as the sign-in named it.
    #[schema(format = "uri")]
    pub redirect_uri: String,
    pub client_id: String,
    #[schema(min_length = 43, max_length = 128)]
    pub code_verifier: String,
}

/// A governance token, answered once and kept nowhere, and the seconds it lasts.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = GovernanceToken, examples(json!({
    "access_token": "header.claims.signature",
    "token_type": "Bearer",
    "expires_in": 900
})))]
pub struct GovernanceTokenBody {
    pub access_token: String,
    #[schema(schema_with = bearer_types)]
    pub token_type: String,
    #[schema(minimum = 1, maximum = 3600)]
    pub expires_in: i64,
}

/// Why a code traded for nothing, never saying more (RFC 6749, section 5.2).
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = GrantError, examples(json!({"error": "invalid_grant"})))]
pub struct GrantErrorBody {
    #[schema(schema_with = invalid_grant)]
    pub error: String,
}

/// The governance token's person, as their provider vouched for them and as the project knows
/// them, the project with the name its operator gave it, the client the token was issued to, and
/// when it expires.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Governor, examples(json!({
    "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
    "project_name": "notes",
    "person_id": "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f",
    "issuer": "https://accounts.acme.example",
    "subject": "248289761001",
    "client_id": "xor-cli",
    "expires_at": "2026-12-18T23:00:00Z"
})))]
pub struct GovernorBody {
    #[schema(format = "uuid")]
    pub project_id: String,
    pub project_name: String,
    #[schema(format = "uuid")]
    pub person_id: String,
    pub issuer: String,
    pub subject: String,
    pub client_id: String,
    #[schema(format = "date-time")]
    pub expires_at: String,
}

/// A governance sign-out: of the token it comes with, or with `all` of every governance token of
/// its person in the project.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = GovernanceSignOut, examples(json!({}), json!({"all": true})))]
pub struct GovernanceSignOutBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub all: Option<bool>,
}
