//! The rules of interface trees, without I/O: a tree's nodes, each of one kind, the tree an
//! approval shows, built from the step's declaration, its facts and the texts the builder wrote,
//! and the action an answer names. Every value in a tree is data: a text is never markup, and a
//! fact's value is the JSON that leaves.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The version of the first tree shown for an approval.
pub const FIRST_VERSION: u32 = 1;
/// The id of the effect, the root of an approval's tree.
const EFFECT: &str = "effect";
/// The id of the text node of the tool's description.
const DESCRIPTION: &str = "description";

/// A tree as the platform shows it: an answer names one of its actions and its version. A field
/// no node has is dropped when a tree is read, so only these fields ever leave, and an app accepts
/// fields added later, as every answer of the platform API lets it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[schemars(title = "Interface tree", example = example_tree())]
pub struct InterfaceTree {
    #[schemars(extend("format" = "uuid"))]
    pub id: String,
    /// The version shown; only an answer naming it is taken.
    #[schemars(range(min = 1))]
    pub version: u32,
    pub root: Node,
}

/// One node of a tree, by its id, unique within the tree, and its kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[schemars(rename = "TreeNode", example = serde_json::json!({"kind": "action", "id": "approve", "action": "approve"}))]
pub enum Node {
    /// The call a tool asks to make: its tool, the connector and host it reaches, its request, and
    /// whether it changes something outside rather than only reading; its children say the rest.
    Effect {
        id: String,
        tool: String,
        connector: String,
        host: String,
        method: String,
        path: String,
        write: bool,
        children: Vec<Node>,
    },
    /// A value the call sends, by its name, where it travels, and its value as it will leave.
    Fact {
        id: String,
        name: String,
        #[serde(rename = "in")]
        travels: Travel,
        /// Any JSON value, written as it leaves.
        value: Value,
    },
    /// A text the project's builder wrote, shown as text.
    Text { id: String, text: String },
    /// An answer the person may give.
    Action { id: String, action: Action },
}

/// Where a fact travels in the call.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "TreeTravel", example = &"body")]
pub enum Travel {
    Path,
    Query,
    Body,
}

impl Travel {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "path" => Some(Self::Path),
            "query" => Some(Self::Query),
            "body" => Some(Self::Body),
            _ => None,
        }
    }
}

/// What an action answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(rename = "TreeAction", example = &"approve")]
pub enum Action {
    Approve,
    Reject,
}

impl Action {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Approve => "approve",
            Self::Reject => "reject",
        }
    }
}

/// A tree with a node of each kind: the effect of a note's creation, its tool's description, its
/// one fact, and both answers.
pub fn example_tree() -> Value {
    serde_json::json!({
        "id": "5f0c7a3e-2b1d-4e8f-9a6c-3d2e1f0a9b8c",
        "version": 1,
        "root": {
            "kind": "effect",
            "id": "effect",
            "tool": "add_note",
            "connector": "notes",
            "host": "api.notes.example",
            "method": "POST",
            "path": "/notes",
            "write": true,
            "children": [
                {"kind": "text", "id": "description", "text": "Adds a note."},
                {"kind": "fact", "id": "fact-text", "name": "text", "in": "body", "value": "hello"},
                {"kind": "action", "id": "approve", "action": "approve"},
                {"kind": "action", "id": "reject", "action": "reject"}
            ]
        }
    })
}

/// What an approval's tree shows: the call as its step makes it, with the endpoint's declaration,
/// each fact the step sends, in canonical order, and the texts the builder wrote for its tool.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub tool: String,
    pub connector: String,
    pub host: String,
    pub method: String,
    pub path: String,
    pub write: bool,
    /// Each fact by its name, where it travels and its value as it will leave.
    pub facts: Vec<(String, Travel, Value)>,
    /// The tool's description; an empty one is not shown.
    pub description: String,
}

/// Each fact of `canonical`, a step's facts in canonical form, in its order, with where
/// `declared` says it travels: in the body when it declares none, as a fixture's Grant kept
/// without a declaration sends only body facts. Each value is read from the canonical text, whose
/// numbers are in the form `serde_json` writes, so it is written back as the very text that leaves.
/// An empty text, a step with no facts, shows none; any other text that is no JSON object is an
/// error, so a tree never shows fewer facts than leave.
pub fn shown_facts(
    canonical: &str,
    declared: &BTreeMap<String, Travel>,
) -> Result<Vec<(String, Travel, Value)>, serde_json::Error> {
    if canonical.is_empty() {
        return Ok(Vec::new());
    }
    let facts: Map<String, Value> = serde_json::from_str(canonical)?;
    Ok(facts
        .into_iter()
        .map(|(name, value)| {
            let travels = declared.get(&name).copied().unwrap_or(Travel::Body);
            (name, travels, value)
        })
        .collect())
}

/// The tree's root for `shown`: the effect, holding the builder's text, then each fact, then the
/// two answers.
pub fn effect_tree(shown: Shown) -> Node {
    let mut children = Vec::new();
    if !shown.description.is_empty() {
        children.push(Node::Text {
            id: DESCRIPTION.to_owned(),
            text: shown.description,
        });
    }
    children.extend(
        shown
            .facts
            .into_iter()
            .map(|(name, travels, value)| Node::Fact {
                id: format!("fact-{name}"),
                name,
                travels,
                value,
            }),
    );
    children.extend(
        [Action::Approve, Action::Reject].map(|action| Node::Action {
            id: action.as_str().to_owned(),
            action,
        }),
    );
    Node::Effect {
        id: EFFECT.to_owned(),
        tool: shown.tool,
        connector: shown.connector,
        host: shown.host,
        method: shown.method,
        path: shown.path,
        write: shown.write,
        children,
    }
}

impl Node {
    /// The action of the node `id` within this node, itself included; `None` when no action node
    /// has that id.
    pub fn action(&self, id: &str) -> Option<Action> {
        match self {
            Self::Action { id: node, action } if node == id => Some(*action),
            Self::Effect { children, .. } => children.iter().find_map(|child| child.action(id)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
