//! Trees' use cases: showing the tree of an approval once, as its first version, and reading the
//! version that answers it.

use crate::database::{StoreError, Work};
use crate::ids::{AgentSessionId, ApprovalId, ProjectId};

use super::domain::{FIRST_VERSION, InterfaceTree, Shown, effect_tree};
use super::ports::TreeStore;

/// Builds the tree `shown` says for `approval`, and keeps it as its first version, as part of
/// `work`: the tree as shown, in `session` when a session shows it.
pub async fn show_tree(
    store: &impl TreeStore,
    work: &mut Work,
    shown_in: (&ProjectId, &ApprovalId, Option<&AgentSessionId>),
    shown: Shown,
) -> Result<InterfaceTree, StoreError> {
    let root = effect_tree(shown);
    store.keep(work, shown_in, (FIRST_VERSION, &root)).await
}

/// The newest tree shown for `approval`, the only one whose version answers it, read as part of
/// `work`.
pub async fn newest_tree(
    store: &impl TreeStore,
    work: &mut Work,
    approval: &ApprovalId,
) -> Result<Option<InterfaceTree>, StoreError> {
    store.newest(work, approval).await
}
