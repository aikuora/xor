//! A change as the deploy API answers it: one object per change, named by `kind`, with every value
//! as text, so a client prints it without knowing the project format's types.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

use super::super::domain::Change;

/// One change that waits for a project admin: a connector, an endpoint or a tool, as the version
/// declares it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[schema(as = Change, examples(
    json!({"kind": "connector", "name": "notes", "host": "api.notes.example", "credential": "bearer"}),
    json!({"kind": "endpoint", "connector": "notes", "name": "create", "method": "POST", "path": "/notes", "effect": "write", "facts": {"text": "body"}}),
    json!({"kind": "tool", "name": "add_note", "uses": ["notes.create"]})
))]
pub enum ChangeBody {
    /// A connector that is new, or whose host or credential kind changed.
    Connector {
        name: String,
        host: String,
        credential: String,
    },
    /// An endpoint that is new, or whose method, path, effect or facts changed; each fact with
    /// where it travels (`path`, `query` or `body`).
    Endpoint {
        connector: String,
        name: String,
        method: String,
        path: String,
        effect: String,
        facts: BTreeMap<String, String>,
    },
    /// A tool that is new, or uses an endpoint it did not use before.
    Tool { name: String, uses: Vec<String> },
}

/// A value of the project format as the text the format writes it with, such as `POST` or `body`.
fn text(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

impl From<Change> for ChangeBody {
    fn from(change: Change) -> Self {
        match change {
            Change::Connector {
                name,
                host,
                credential,
            } => Self::Connector {
                name,
                host,
                credential: text(credential),
            },
            Change::Endpoint {
                connector,
                name,
                method,
                path,
                effect,
                facts,
            } => Self::Endpoint {
                connector,
                name,
                method: text(method),
                path,
                effect: text(effect),
                facts: facts
                    .into_iter()
                    .map(|(fact, travels)| (fact, text(travels)))
                    .collect(),
            },
            Change::Tool { name, uses } => Self::Tool { name, uses },
        }
    }
}
