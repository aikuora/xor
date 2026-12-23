//! An approval of a step's exact effect: where it stands, how long it waits, and which answer it
//! takes. It is answered once, only while pending and within its lifetime, only with an action of
//! the tree it was shown in, naming that tree's version.

use crate::ids::{PersonId, RunId, StepId};
use crate::trees::{Action, InterfaceTree};

/// How long an approval waits unless the operator sets another lifetime, and the longest it may.
pub const APPROVAL_DEFAULT_SECONDS: u32 = 24 * 3600;
pub const APPROVAL_MAX_SECONDS: u32 = 168 * 3600;

/// How long an approval waits for its answer before it expires: positive, and at most
/// `APPROVAL_MAX_SECONDS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApprovalLifetime(u32);

impl ApprovalLifetime {
    pub fn new(seconds: u32) -> Option<Self> {
        (1..=APPROVAL_MAX_SECONDS)
            .contains(&seconds)
            .then_some(Self(seconds))
    }

    pub fn seconds(self) -> u32 {
        self.0
    }
}

impl Default for ApprovalLifetime {
    fn default() -> Self {
        Self(APPROVAL_DEFAULT_SECONDS)
    }
}

/// Where an approval stands: waiting for its answer, answered, past its lifetime, or cancelled by
/// a revocation that failed its run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalState {
    Pending,
    Approved,
    Rejected,
    Expired,
    Cancelled,
}

impl ApprovalState {
    pub const ALL: [Self; 5] = [
        Self::Pending,
        Self::Approved,
        Self::Rejected,
        Self::Expired,
        Self::Cancelled,
    ];

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|state| state.as_str() == text)
    }

    /// The state an answer with `action` leaves an approval in.
    pub fn answered(action: Action) -> Self {
        match action {
            Action::Approve => Self::Approved,
            Action::Reject => Self::Rejected,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::Rejected => "rejected",
            Self::Expired => "expired",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Who answered an approval, with which node of which version of its tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnsweredBy {
    pub person: PersonId,
    pub version: u32,
    pub node: String,
}

/// An approval as kept: its run, the step it lets leave, which an approval opened before steps
/// has none of, the person who answers it, where it stands, whether its lifetime passed, and its
/// answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Approval {
    pub run: RunId,
    pub step: Option<StepId>,
    pub person: Option<PersonId>,
    pub state: ApprovalState,
    pub past: bool,
    pub answered: Option<AnsweredBy>,
}

impl Approval {
    /// Whether it is pending past its lifetime, and so expires now.
    pub fn expires(&self) -> bool {
        self.state == ApprovalState::Pending && self.past
    }
}

/// How a run whose step was not approved ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotApproved {
    Rejected,
    Expired,
}

/// Why an answer was refused: the approval is no longer pending, its lifetime passed, the answer
/// names another version than its tree's, or a node that is no action of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Conflict {
    Answered,
    Expired,
    Cancelled,
    Version,
    Node,
}

impl Conflict {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Answered => "answered",
            Self::Expired => "expired",
            Self::Cancelled => "cancelled",
            Self::Version => "version",
            Self::Node => "node",
        }
    }
}

/// What an answer of `approval` naming `node` of the tree's version `version` does, given the
/// newest tree it was shown in: the action of that node, only while the approval is pending,
/// within its lifetime, and the version named is that tree's, the only one that answers it.
pub fn judge_answer(
    approval: &Approval,
    tree: Option<&InterfaceTree>,
    (version, node): (u32, &str),
) -> Result<Action, Conflict> {
    match approval.state {
        ApprovalState::Pending if approval.past => return Err(Conflict::Expired),
        ApprovalState::Pending => {}
        ApprovalState::Approved | ApprovalState::Rejected => return Err(Conflict::Answered),
        ApprovalState::Expired => return Err(Conflict::Expired),
        ApprovalState::Cancelled => return Err(Conflict::Cancelled),
    }
    let tree = tree
        .filter(|tree| tree.version == version)
        .ok_or(Conflict::Version)?;
    tree.root.action(node).ok_or(Conflict::Node)
}
