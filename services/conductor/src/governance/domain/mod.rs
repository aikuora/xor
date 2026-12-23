//! The rules of governance, without I/O: whether a call waits for approval comes only from the
//! Grant, a Grant applies only while the project's newest version declares exactly what was
//! approved, in `approvals`, an approval is answered once, within its lifetime, with an action of
//! the tree it was shown in, and, in `reviews`, who may approve a version's changes while the
//! project's review setting requires a review.

mod approvals;
mod reviews;
mod uses;

pub use approvals::{
    AnsweredBy, Approval, ApprovalLifetime, ApprovalState, Conflict, NotApproved, judge_answer,
};
pub use reviews::{Held, Passing, Review, ReviewRefusal, judge, review, settable};
pub use uses::{Approved, Newest, Scope, Standing, Use, applies};

use crate::ids::VersionId;

/// Whether a Grant's endpoint reads or writes, as the project admin approved it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Read,
    Write,
}

impl Effect {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "read" => Some(Self::Read),
            "write" => Some(Self::Write),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Read => "read",
            Self::Write => "write",
        }
    }
}

/// The HTTP methods a connector's endpoint may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl Method {
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "GET" => Some(Self::Get),
            "POST" => Some(Self::Post),
            "PUT" => Some(Self::Put),
            "PATCH" => Some(Self::Patch),
            "DELETE" => Some(Self::Delete),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
        }
    }
}

/// One exact endpoint of a connector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub connector: String,
    /// The endpoint's name within its connector, by which a tool calls it.
    pub name: String,
    pub method: Method,
    pub path: String,
}

/// What a tool may call, and whether that call reads or writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub endpoint: Endpoint,
    pub effect: Effect,
}

/// What decides a tool call: the Grant of each endpoint the tool uses, and the version they were
/// decided by, the project's newest active one; none for a project with no version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decided {
    pub grants: Vec<Grant>,
    pub version: Option<VersionId>,
}

/// The name of a tool: lowercase letters, digits and `_`, at most 64 characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolName(String);

/// The longest tool name a project may declare.
pub const TOOL_NAME_MAX: usize = 64;

impl ToolName {
    pub fn parse(text: &str) -> Option<Self> {
        let valid = !text.is_empty()
            && text.len() <= TOOL_NAME_MAX
            && text
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
        valid.then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests;
