//! The project format: the manifest a project's build reads from its component's `manifest`
//! export, which the platform keeps with each version. Its JSON Schema,
//! `contracts/external/project.schema.json`, is generated from these types. Fields are only ever
//! added; a manifest with a format or a field this conductor does not know is refused, naming it,
//! so no declaration is silently dropped.

use std::collections::BTreeMap;

pub use protocol::ProviderKind;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The format this conductor reads: the major of the schema's `x-version`.
pub const FORMAT: u32 = 1;
/// What a connector, endpoint, fact, tool, model provider, model or agent may be named.
pub const NAME_PATTERN: &str = "^[a-z][a-z0-9_]{0,63}$";
/// What a model's id at its provider may be: no `/` or `?`, so it never changes a provider's path.
pub const MODEL_ID_PATTERN: &str = "^[A-Za-z0-9][A-Za-z0-9._:-]{0,127}$";
/// The most model providers and the most agents a project declares.
pub const PROVIDERS_MAX: usize = 16;
pub const AGENTS_MAX: usize = 16;
/// The most tools an agent offers.
pub const AGENT_TOOLS_MAX: usize = 64;
/// The most output tokens a model may be given per call, and what it is given when it names none.
pub const OUTPUT_MAX: u32 = 65_536;
pub const OUTPUT_DEFAULT: u32 = 8_192;
/// The longest agent's description, in characters, and its longest instructions, in bytes.
pub const DESCRIPTION_MAX_CHARS: usize = 1024;
pub const INSTRUCTIONS_MAX_BYTES: usize = 32 * 1024;
/// The largest tool input schema, in bytes of compact JSON.
pub const INPUT_MAX_BYTES: usize = 16 * 1024;

/// What a project declares: every connector its tools call, every tool, and its agents with the
/// models and model providers they run on.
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
    /// The model providers the models run on, each with its own key.
    #[serde(default)]
    #[schemars(length(max = PROVIDERS_MAX))]
    pub providers: Vec<Provider>,
    /// The models the agents run on; any number, within the manifest's size.
    #[serde(default)]
    pub models: Vec<Model>,
    #[serde(default)]
    #[schemars(length(max = AGENTS_MAX))]
    pub agents: Vec<Agent>,
}

/// A manifest with one connector of one endpoint, the tool that uses it, and an agent that offers
/// that tool, on a model of one provider.
fn example() -> Value {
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
        "tools": [{
            "name": "add_note",
            "description": "Adds a note.",
            "uses": ["notes.create"],
            "input": {
                "$schema": "https://json-schema.org/draft/2020-12/schema",
                "type": "object",
                "properties": {"text": {"type": "string"}},
                "required": ["text"]
            }
        }],
        "providers": [{"name": "anthropic", "kind": "anthropic"}],
        "models": [{"name": "standard", "provider": "anthropic", "id": "claude-sonnet-4-5"}],
        "agents": [{
            "name": "assistant",
            "description": "Keeps the user's notes.",
            "instructions": "Add a note when asked to.",
            "model": "standard",
            "tools": ["add_note"]
        }]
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
    /// Its input as a JSON Schema object (Draft 2020-12), at most 16 KiB; an agent offers only a
    /// tool that has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Map<String, Value>")]
    pub input: Option<Map<String, Value>>,
}

/// Where models run: a name the project chooses and the API it speaks, at the kind's own address
/// or the one the operator sets, never one the project names.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Provider {
    #[schemars(regex(pattern = NAME_PATTERN))]
    pub name: String,
    pub kind: ProviderKind,
}

/// A model an agent runs on: of which provider, its id there, how much it reasons, and the most
/// tokens it writes per call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Model {
    #[schemars(regex(pattern = NAME_PATTERN))]
    pub name: String,
    /// The name of a provider the manifest declares.
    pub provider: String,
    /// The model's id as its provider names it.
    #[schemars(regex(pattern = MODEL_ID_PATTERN))]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Reasoning")]
    pub reasoning: Option<Reasoning>,
    /// The most output tokens per call.
    #[serde(default = "output_default")]
    #[schemars(range(min = 1, max = OUTPUT_MAX))]
    pub output: u32,
}

fn output_default() -> u32 {
    OUTPUT_DEFAULT
}

/// How much a model reasons before it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Reasoning {
    Low,
    Medium,
    High,
}

/// An agent: what it is for, its instructions, the model it runs on and the tools it may use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    #[schemars(regex(pattern = NAME_PATTERN))]
    pub name: String,
    #[schemars(length(min = 1, max = DESCRIPTION_MAX_CHARS))]
    pub description: String,
    /// What the model is told first, from 1 byte to 32 KiB in UTF-8.
    #[schemars(length(min = 1, max = INSTRUCTIONS_MAX_BYTES))]
    pub instructions: String,
    /// The name of a model the manifest declares.
    pub model: String,
    /// The names of the tools it offers, each declared with an input.
    #[schemars(length(max = AGENT_TOOLS_MAX))]
    pub tools: Vec<String>,
}
