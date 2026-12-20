//! The project format: the manifest a project's build reads from its component's `manifest`
//! export, which the platform keeps with each version. Its JSON Schema,
//! `contracts/external/project.schema.json`, is generated from these types. Fields are only ever
//! added; a manifest with a format or a field this conductor does not know is refused, naming it,
//! so no declaration is silently dropped.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// The format this conductor reads: the major of the schema's `x-version`.
pub const FORMAT: u32 = 1;
/// What a connector, endpoint, fact or tool may be named.
pub const NAME_PATTERN: &str = "^[a-z][a-z0-9_]{0,63}$";

/// What a project declares: every connector its tools call, and every tool.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    title = "Project manifest",
    example = example()
)]
pub struct Manifest {
    /// The project format the manifest is written in; this version reads format 1.
    pub format: u32,
    pub connectors: Vec<Connector>,
    pub tools: Vec<Tool>,
}

/// A manifest with one connector of one endpoint, and the tool that uses it.
fn example() -> serde_json::Value {
    serde_json::json!({
        "format": 1,
        "connectors": [{
            "name": "notes",
            "host": "api.notes.example",
            "credential": {"kind": "bearer"},
            "endpoints": {"create": {
                "method": "POST",
                "path": "/notes",
                "effect": "write",
                "facts": {"text": {"in": "body"}}
            }}
        }],
        "tools": [{"name": "add_note", "description": "Adds a note.", "uses": ["notes.create"]}]
    })
}

/// Where tools may call, and the kind of credential the project admin enters for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Connector {
    #[schemars(regex(pattern = NAME_PATTERN))]
    pub name: String,
    /// The host the connector calls, over HTTPS.
    #[schemars(length(min = 1, max = 253))]
    pub host: String,
    pub credential: Credential,
    /// Each endpoint by its name.
    #[schemars(extend("propertyNames" = {"pattern": NAME_PATTERN}))]
    pub endpoints: BTreeMap<String, Endpoint>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Credential {
    pub kind: CredentialKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum CredentialKind {
    Bearer,
}

/// One call a connector allows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Endpoint {
    pub method: Method,
    /// The path below the host, starting with `/`.
    #[schemars(length(min = 1, max = 1024))]
    pub path: String,
    /// The builder's proposal; the project admin decides.
    pub effect: Effect,
    /// Each fact by its name: a value approvals show, and where it travels.
    #[schemars(extend("propertyNames" = {"pattern": NAME_PATTERN}))]
    pub facts: BTreeMap<String, Fact>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Read,
    Write,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    /// Where the fact travels in the call.
    #[serde(rename = "in")]
    pub travels: Travel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Travel {
    Path,
    Query,
    Body,
}

/// What the AI can call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    #[schemars(regex(pattern = NAME_PATTERN))]
    pub name: String,
    #[schemars(length(max = 1024))]
    pub description: String,
    /// The endpoints it may call, each `<connector>.<endpoint>`.
    pub uses: Vec<String>,
}
