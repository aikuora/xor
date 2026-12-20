//! A manifest as the uses a project admin approves, one per tool and endpoint with its values, and
//! back: what was approved, as the manifest a version's changes are measured against, so only what
//! differs from it waits for a project admin.

use std::collections::BTreeMap;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::governance::{self, ToolName, Use};

use super::changes::{Change, changes};
use super::manifest::{
    Connector, Credential, Effect, Endpoint, FORMAT, Fact, Manifest, Method, Tool,
};

/// A value of the project format as the text the format writes it with, such as `POST`.
fn text(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        _ => String::new(),
    }
}

/// The value of the project format that `text` writes, if any.
fn read<T: DeserializeOwned>(text: &str) -> Option<T> {
    serde_json::from_value(Value::String(text.to_owned())).ok()
}

/// Each tool's use of each endpoint `manifest` declares, with the values it declares for it.
pub fn uses(manifest: &Manifest) -> Vec<Use> {
    let mut found = Vec::new();
    for tool in &manifest.tools {
        let Some(name) = ToolName::parse(&tool.name) else {
            continue;
        };
        for used in &tool.uses {
            let Some((connector, endpoint)) = used.split_once('.') else {
                continue;
            };
            let Some(connector) = manifest
                .connectors
                .iter()
                .find(|each| each.name == connector)
            else {
                continue;
            };
            if let Some(declared) = connector.endpoints.get(endpoint) {
                found.extend(one(&name, connector, endpoint, declared));
            }
        }
    }
    found
}

fn one(tool: &ToolName, connector: &Connector, name: &str, declared: &Endpoint) -> Option<Use> {
    Some(Use {
        tool: tool.clone(),
        endpoint: governance::Endpoint {
            connector: connector.name.clone(),
            name: name.to_owned(),
            method: governance::Method::parse(&text(declared.method))?,
            path: declared.path.clone(),
        },
        effect: governance::Effect::parse(&text(declared.effect))?,
        host: connector.host.clone(),
        credential: text(connector.credential.kind),
        facts: declared
            .facts
            .iter()
            .map(|(fact, how)| (fact.clone(), text(how.travels)))
            .collect(),
    })
}

/// What was approved, as a manifest: each approved use's connector, endpoint and tool, a later
/// approval's values in place of an earlier one's.
pub fn approved_manifest(approved: &[Use]) -> Manifest {
    let mut connectors: BTreeMap<String, Connector> = BTreeMap::new();
    let mut tools: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for each in approved {
        if add(&mut connectors, each).is_some() {
            tools
                .entry(each.tool.as_str().to_owned())
                .or_default()
                .push(format!(
                    "{}.{}",
                    each.endpoint.connector, each.endpoint.name
                ));
        }
    }
    Manifest {
        format: FORMAT,
        connectors: connectors.into_values().collect(),
        tools: tools
            .into_iter()
            .map(|(name, uses)| Tool {
                name,
                description: String::new(),
                uses,
                input: None,
            })
            .collect(),
        ..Manifest::default()
    }
}

/// Adds the connector and the endpoint of an approved use to `connectors`, its values in place of
/// any added before; `None` when a value is not one the project format writes.
fn add(connectors: &mut BTreeMap<String, Connector>, each: &Use) -> Option<()> {
    let kind = read(&each.credential)?;
    let endpoint = Endpoint {
        method: read::<Method>(each.endpoint.method.as_str())?,
        path: each.endpoint.path.clone(),
        effect: read::<Effect>(each.effect.as_str())?,
        facts: each
            .facts
            .iter()
            .filter_map(|(fact, travels)| {
                Some((
                    fact.clone(),
                    Fact {
                        travels: read(travels)?,
                    },
                ))
            })
            .collect(),
    };
    let connector = connectors
        .entry(each.endpoint.connector.clone())
        .or_insert_with(|| Connector {
            name: each.endpoint.connector.clone(),
            host: String::new(),
            credential: Credential { kind },
            endpoints: BTreeMap::new(),
        });
    connector.host.clone_from(&each.host);
    connector.credential = Credential { kind };
    connector
        .endpoints
        .insert(each.endpoint.name.clone(), endpoint);
    Some(())
}

/// What `manifest` declares that some tool uses: a connector or an endpoint no tool uses allows no
/// call, so there is nothing of it to approve.
fn used(manifest: &Manifest) -> Manifest {
    let wanted: Vec<&str> = manifest
        .tools
        .iter()
        .flat_map(|tool| tool.uses.iter().map(String::as_str))
        .collect();
    let connectors = manifest
        .connectors
        .iter()
        .filter_map(|connector| {
            let endpoints: BTreeMap<String, Endpoint> = connector
                .endpoints
                .iter()
                .filter(|(name, _)| wanted.contains(&format!("{}.{name}", connector.name).as_str()))
                .map(|(name, endpoint)| (name.clone(), endpoint.clone()))
                .collect();
            (!endpoints.is_empty()).then(|| Connector {
                endpoints,
                ..connector.clone()
            })
        })
        .collect();
    Manifest {
        connectors,
        ..manifest.clone()
    }
}

/// The changes of `next` that wait for a project admin: what it lets its tools call that differs
/// from what was approved, so what an earlier approval covers carries over.
pub fn waiting(approved: &[Use], next: &Manifest) -> Vec<Change> {
    changes(Some(&approved_manifest(approved)), &used(next))
}
