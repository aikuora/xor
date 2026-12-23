//! The wire types of builds in the work contract: a version's bundle handed out to `sandbox`, and
//! the manifest it read from the compiled component with that component's SHA-256, or why the
//! version is refused.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// The largest bundle a version may upload, in bytes; the deploy API refuses a larger one.
pub const BUNDLE_MAX_BYTES: usize = 8 * 1024 * 1024;
/// The largest manifest `sandbox` reports, in bytes.
pub const MANIFEST_MAX_BYTES: usize = 256 * 1024;
/// The longest reason for a refusal, in characters.
pub const REFUSAL_MAX_CHARS: usize = 4096;
/// The largest component a build may keep, in bytes; the work API refuses a larger one.
pub const COMPONENT_MAX_BYTES: usize = 64 * 1024 * 1024;
/// The media type a component travels as.
pub const COMPONENT_MEDIA_TYPE: &str = "application/wasm";
/// Whether `text` is a SHA-256 as the work contract writes it, 64 lowercase hexadecimal digits, so
/// a unit may name a file or compare a digest with it.
#[must_use]
pub fn is_sha256(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|digit| digit.is_ascii_digit() || (b'a'..=b'f').contains(&digit))
}

/// One version to build: its bundle, one ES module with every dependency inlined.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({
    "version_id": "7d1e0c52-3f9a-4b6e-9a0d-1c2b3d4e5f60",
    "bundle": "export function manifest() { return \"{}\"; }"
})))]
pub struct Build {
    #[schema(format = "uuid")]
    pub version_id: String,
    #[schema(max_length = 8_388_608)]
    pub bundle: String,
}

/// How a build ended: the manifest read twice and alike, with the SHA-256 of the component it was
/// read from, which the build sent before, or why the version is refused. Exactly one of a manifest
/// and a refusal is present, and the component's SHA-256 only with the manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({
        "manifest": "{\"format\":1,\"connectors\":[],\"tools\":[]}",
        "component_sha256": "9f2c1d0e8b7a6f5e4d3c2b1a0f9e8d7c6b5a4f3e2d1c0b9a8f7e6d5c4b3a2f10"
    }),
    json!({"refusal": "the manifest answered differently on a second read"})
))]
pub struct BuildResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(max_length = 262_144)]
    pub manifest: Option<String>,
    /// The SHA-256 of the component the manifest was read from, in lowercase hexadecimal: the
    /// version becomes active only if the component kept for it has this SHA-256.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(pattern = "^[0-9a-f]{64}$")]
    pub component_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(max_length = 4096)]
    pub refusal: Option<String>,
}

/// The projects with work waiting, so `sandbox` knows which to start a process for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"projects": ["0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01"]})))]
pub struct ProjectsWithWork {
    pub projects: Vec<String>,
}
