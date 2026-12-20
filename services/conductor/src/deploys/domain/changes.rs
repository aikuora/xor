//! What a version adds or changes that waits for a project admin: a connector that is new or whose
//! host or credential kind changed, an endpoint that is new or whose method, path, effect or facts
//! changed, and a tool that is new or uses an endpoint it did not use before. A connector, endpoint,
//! tool or use a version removes entirely waits for no one, nor does a change with no effect on what
//! may be called, such as a tool's description.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::manifest::{CredentialKind, Effect, Manifest, Method, Travel};

/// One change that waits for a project admin, with what the project admin needs to decide it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Change {
    Connector {
        name: String,
        host: String,
        credential: CredentialKind,
    },
    Endpoint {
        connector: String,
        name: String,
        method: Method,
        path: String,
        effect: Effect,
        facts: BTreeMap<String, Travel>,
    },
    Tool {
        name: String,
        uses: Vec<String>,
    },
}

/// Every change `next` makes to `previous`, the project's active version; with none, everything
/// `next` declares.
pub fn changes(previous: Option<&Manifest>, next: &Manifest) -> Vec<Change> {
    let empty = Manifest::default();
    let previous = previous.unwrap_or(&empty);
    let mut found = Vec::new();
    for connector in &next.connectors {
        let before = previous
            .connectors
            .iter()
            .find(|each| each.name == connector.name);
        if before.is_none_or(|before| {
            before.host != connector.host || before.credential != connector.credential
        }) {
            found.push(Change::Connector {
                name: connector.name.clone(),
                host: connector.host.clone(),
                credential: connector.credential.kind,
            });
        }
        for (name, endpoint) in &connector.endpoints {
            if before.and_then(|before| before.endpoints.get(name)) != Some(endpoint) {
                found.push(Change::Endpoint {
                    connector: connector.name.clone(),
                    name: name.clone(),
                    method: endpoint.method,
                    path: endpoint.path.clone(),
                    effect: endpoint.effect,
                    facts: endpoint
                        .facts
                        .iter()
                        .map(|(fact, how)| (fact.clone(), how.travels))
                        .collect(),
                });
            }
        }
    }
    for tool in &next.tools {
        let before = previous.tools.iter().find(|each| each.name == tool.name);
        if before.is_none_or(|before| tool.uses.iter().any(|used| !before.uses.contains(used))) {
            found.push(Change::Tool {
                name: tool.name.clone(),
                uses: tool.uses.clone(),
            });
        }
    }
    found
}
