//! What a project admin approves: each tool's use of each endpoint, with every value the version
//! declares for it. A Grant keeps those values, and applies only while the project's newest version
//! declares the same use with the same values, so nothing runs with values no one approved.

use std::collections::BTreeMap;

use crate::ids::{PersonId, RevocationId, VersionId};

use super::{Effect, Endpoint, ToolName};

/// One tool's use of one endpoint, with the values a version declares for it: the connector's
/// host and credential kind, and the endpoint's method, path, effect and facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    pub tool: ToolName,
    pub endpoint: Endpoint,
    pub effect: Effect,
    pub host: String,
    /// The kind of credential the connector needs, such as `bearer`.
    pub credential: String,
    /// Each fact by its name, and where it travels: `path`, `query` or `body`.
    pub facts: BTreeMap<String, String>,
}

/// The project's newest kept version: the one whose changes a project admin approves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Newest {
    pub version: VersionId,
    /// The `sha256()` of its manifest's text, in lowercase hexadecimal.
    pub hash: String,
    pub uses: Vec<Use>,
    /// The person who deployed it; `None` for a deploy that named no one.
    pub deployed_by: Option<PersonId>,
}

/// What an approval binds: the version a project admin saw, by its id and its manifest's hash.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approved {
    pub version: VersionId,
    pub hash: String,
}

/// Whether a Grant kept with `kept`, the values it was approved with, applies now: always when the
/// project has no kept version, which only a fixture's Grant without values meets; otherwise only
/// while the newest version declares that very use.
pub fn applies(kept: Option<&Use>, newest: Option<&[Use]>) -> bool {
    match (newest, kept) {
        (None, _) => true,
        (Some(uses), Some(kept)) => uses.contains(kept),
        (Some(_), None) => false,
    }
}

/// Where a tool's use of an endpoint stands for a call: allowed by a Grant that applies, ended by
/// the revocation of its Grant, or without any Grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    Applies,
    Revoked(RevocationId),
    Missing,
}

/// What a revocation covers: the calls through one connector, or only one tool's calls to one of
/// its endpoints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scope {
    pub connector: String,
    /// The tool and the endpoint, for a Grant; `None` for a connector's credential.
    pub use_of: Option<(ToolName, Endpoint)>,
}

impl Scope {
    /// Whether a call of a run of `tool` that went to `connector` with `method` and `path`, as the
    /// record keeps it, depends on what was revoked.
    pub fn covers(&self, tool: &ToolName, (connector, method, path): (&str, &str, &str)) -> bool {
        self.connector == connector
            && self.use_of.as_ref().is_none_or(|(covered, endpoint)| {
                covered == tool && endpoint.method.as_str() == method && endpoint.path == path
            })
    }
}

#[cfg(test)]
mod tests {
    use super::super::Method;
    use super::*;

    fn notes(path: &str) -> Use {
        Use {
            tool: ToolName::parse("add_note").unwrap(),
            endpoint: Endpoint {
                connector: "notes".to_owned(),
                name: "create".to_owned(),
                method: Method::Post,
                path: path.to_owned(),
            },
            effect: Effect::Write,
            host: "api.notes.example".to_owned(),
            credential: "bearer".to_owned(),
            facts: BTreeMap::from([("text".to_owned(), "body".to_owned())]),
        }
    }

    #[test]
    fn a_grant_applies_only_while_the_newest_version_declares_its_values() {
        let kept = notes("/notes");
        assert!(applies(Some(&kept), Some(&[notes("/notes")])));
        assert!(!applies(Some(&kept), Some(&[notes("/notes/v2")])));
        assert!(!applies(Some(&kept), Some(&[])));
        let mut moved = notes("/notes");
        moved.host = "api2.notes.example".to_owned();
        assert!(!applies(Some(&kept), Some(&[moved])));
    }

    #[test]
    fn a_grant_without_values_applies_only_without_any_version() {
        assert!(applies(None, None));
        assert!(!applies(None, Some(&[notes("/notes")])));
    }

    #[test]
    fn a_scope_covers_its_connector_or_only_its_tools_endpoint() {
        let tool = ToolName::parse("add_note").unwrap();
        let other = ToolName::parse("list_notes").unwrap();
        let credential = Scope {
            connector: "notes".to_owned(),
            use_of: None,
        };
        assert!(credential.covers(&tool, ("notes", "POST", "/notes")));
        assert!(credential.covers(&other, ("notes", "GET", "/notes")));
        assert!(!credential.covers(&tool, ("files", "POST", "/notes")));
        let grant = Scope {
            connector: "notes".to_owned(),
            use_of: Some((tool.clone(), notes("/notes").endpoint)),
        };
        assert!(grant.covers(&tool, ("notes", "POST", "/notes")));
        assert!(!grant.covers(&other, ("notes", "POST", "/notes")));
        assert!(!grant.covers(&tool, ("notes", "GET", "/notes")));
        assert!(!grant.covers(&tool, ("notes", "POST", "/notes/1")));
    }
}
