//! What trees need from outside: where the trees shown for each approval are kept.

use std::future::Future;

use crate::database::{StoreError, Work};
use crate::ids::{AgentSessionId, ApprovalId, ProjectId};

use super::domain::{InterfaceTree, Node};

pub trait TreeStore: Sync {
    /// Keeps, as part of `work`, `root` as the version `version` of the tree shown for `approval`,
    /// in `session` when a session shows it: the tree as kept, with its id.
    fn keep(
        &self,
        work: &mut Work,
        shown_in: (&ProjectId, &ApprovalId, Option<&AgentSessionId>),
        tree: (u32, &Node),
    ) -> impl Future<Output = Result<InterfaceTree, StoreError>> + Send;

    /// The newest version of the tree shown for `approval`, read as part of `work`.
    fn newest(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
    ) -> impl Future<Output = Result<Option<InterfaceTree>, StoreError>> + Send;
}
