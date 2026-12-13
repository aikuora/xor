//! The wire types of builds in the work contract: a version's bundle handed out to `sandbox`, and
//! the manifest it read from the compiled component, or why the version is refused.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

/// The largest bundle a version may upload, in bytes; the deploy API refuses a larger one.
pub const BUNDLE_MAX_BYTES: usize = 8 * 1024 * 1024;
/// The largest manifest `sandbox` reports, in bytes.
pub const MANIFEST_MAX_BYTES: usize = 256 * 1024;
/// The longest reason for a refusal, in characters.
pub const REFUSAL_MAX_CHARS: usize = 4096;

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

/// How a build ended: the manifest read twice and alike, or why the version is refused. Exactly
/// one of the two is present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"manifest": "{\"format\":1,\"connectors\":[],\"tools\":[]}"}),
    json!({"refusal": "the manifest answered differently on a second read"})
))]
pub struct BuildResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(max_length = 262_144)]
    pub manifest: Option<String>,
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
