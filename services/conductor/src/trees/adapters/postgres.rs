//! The trees shown for approvals in conductor's PostgreSQL, each confined to its project. A tree's
//! nodes are kept as the JSON text that was shown, never as `jsonb`, which would write a fact's
//! number in another form than the one that leaves.

use crate::database::{StoreError, Work, unknown};
use crate::ids::{AgentSessionId, ApprovalId, ProjectId};

use super::super::domain::{InterfaceTree, Node};
use super::super::ports::TreeStore;

/// Trees are kept and read only as part of the work of the approval they show, so the store holds
/// no pool of its own.
#[derive(Clone, Default)]
pub struct PgTrees;

impl TreeStore for PgTrees {
    async fn keep(
        &self,
        work: &mut Work,
        (project, approval, session): (&ProjectId, &ApprovalId, Option<&AgentSessionId>),
        (version, root): (u32, &Node),
    ) -> Result<InterfaceTree, StoreError> {
        let text = serde_json::to_string(root).map_err(|error| unknown(&error.to_string()))?;
        let id: String = sqlx::query_scalar(
            "INSERT INTO interface_tree (project_id, approval_id, version, root, session_id)
             VALUES ($1::uuid, $2::uuid, $3, $4, $5::uuid) RETURNING id::text",
        )
        .bind(project.as_str())
        .bind(approval.as_str())
        .bind(i32::try_from(version).unwrap_or(i32::MAX))
        .bind(text)
        .bind(session.map(AgentSessionId::as_str))
        .fetch_one(work.connection())
        .await?;
        Ok(InterfaceTree {
            id,
            version,
            root: root.clone(),
        })
    }

    async fn newest(
        &self,
        work: &mut Work,
        approval: &ApprovalId,
    ) -> Result<Option<InterfaceTree>, StoreError> {
        let row: Option<(String, i32, String)> = sqlx::query_as(
            "SELECT id::text, version, root FROM interface_tree WHERE approval_id = $1::uuid
             ORDER BY version DESC LIMIT 1",
        )
        .bind(approval.as_str())
        .fetch_optional(work.connection())
        .await?;
        let Some((id, version, root)) = row else {
            return Ok(None);
        };
        Ok(Some(InterfaceTree {
            id,
            version: u32::try_from(version).map_err(|_| unknown(&version.to_string()))?,
            root: serde_json::from_str(&root).map_err(|error| unknown(&error.to_string()))?,
        }))
    }
}
