//! A version as the deploy API answers it, and the text the builder reads.

use std::collections::BTreeMap;
use std::fmt::Write;

use serde::Deserialize;

/// Where the build writes the bundle, below the project's folder.
pub const BUNDLE: &str = ".xor/build/project.js";
/// The largest bundle the deploy API takes.
pub const BUNDLE_MAX_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Building,
    Active,
    Refused,
}

/// A change that waits for a tenant admin.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Change {
    Connector {
        name: String,
        host: String,
        credential: String,
    },
    Endpoint {
        connector: String,
        name: String,
        method: String,
        path: String,
        effect: String,
        facts: BTreeMap<String, String>,
    },
    Tool {
        name: String,
        uses: Vec<String>,
    },
    /// A kind this version of `xor` does not know.
    #[serde(other)]
    Unknown,
}

/// The deploy API's `Version`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Version {
    #[serde(rename = "version")]
    pub number: u32,
    pub state: State,
    #[serde(default)]
    pub refusal: Option<String>,
    pub changes: Vec<Change>,
    pub tenant_admins: u32,
}

/// Whether the version runs, so the command succeeds.
pub fn runs(version: &Version) -> bool {
    version.state == State::Active
}

/// One line per change: what it reaches, how, and with which values.
fn line(change: &Change) -> String {
    match change {
        Change::Connector {
            name,
            host,
            credential,
        } => format!("connector {name} → {host} (credential: {credential})"),
        Change::Endpoint {
            connector,
            name,
            method,
            path,
            effect,
            facts,
        } => {
            let facts = if facts.is_empty() {
                "no facts".to_owned()
            } else {
                let each: Vec<String> = facts
                    .iter()
                    .map(|(fact, travel)| format!("{fact} in {travel}"))
                    .collect();
                format!("facts: {}", each.join(", "))
            };
            format!("endpoint {connector}.{name}: {method} {path}, {effect}; {facts}")
        }
        Change::Tool { name, uses } => format!("tool {name} may call {}", uses.join(", ")),
        Change::Unknown => "a change this version of xor cannot show; update xor".to_owned(),
    }
}

/// The answer of `architecture/projects.md`: whether the version runs, each change that waits for
/// a tenant admin, and a warning when the project has one tenant admin.
pub fn answer(version: &Version) -> String {
    let number = version.number;
    match version.state {
        State::Refused => {
            let reason = version.refusal.as_deref().unwrap_or("no reason was given");
            return format!("Version {number} was refused: {reason}\n");
        }
        State::Building => return format!("Version {number} is still building.\n"),
        State::Active => {}
    }
    let mut text = match version.changes.len() {
        0 => format!("Version {number} runs. No change waits for a tenant admin.\n"),
        1 => format!("Version {number} runs. 1 change waits for a tenant admin:\n"),
        count => format!("Version {number} runs. {count} changes wait for a tenant admin:\n"),
    };
    for change in &version.changes {
        let _ = writeln!(text, "  + {}", line(change));
    }
    if version.tenant_admins == 1 {
        text.push_str(
            "This project has 1 tenant admin: invite another, so approvals never wait on one person.\n",
        );
    }
    text
}

#[cfg(test)]
mod tests;
