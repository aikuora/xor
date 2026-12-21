//! A version's changes, approved by a project admin: each tool's use of each endpoint the newest
//! version declares becomes a Grant with its values, so what the next version keeps carries over
//! and what it changes waits again. And where a tool's call of one endpoint stands.

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId};

use super::super::domain::{Approved, Endpoint, Standing, ToolName, Use, applies};

/// A tool's use of an endpoint, and where its Grant stands.
pub type Called = (Endpoint, Standing);
use super::super::ports::{ApprovalRecorder, GovernanceStore, Kept, UseOf, Versions};

#[derive(Debug, thiserror::Error)]
pub enum ChangesRefusal {
    #[error(
        "the version is not the project's newest, or its manifest is not the one shown; approve the newest"
    )]
    Outdated,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// A Grant as a project admin reads it: as it is kept, and whether it applies now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantView {
    pub kept: Kept,
    pub applies: bool,
}

/// Approves, as `person`, the changes of the version `approved` names, only while it is the
/// project's newest with that manifest: a Grant of each use it declares, with its values, written
/// together with the record of the approval.
pub async fn approve_changes(
    store: &impl GovernanceStore,
    versions: &impl Versions,
    recorder: &impl ApprovalRecorder,
    (project, person): (&ProjectId, &PersonId),
    approved: &Approved,
) -> Result<(), ChangesRefusal> {
    let newest = versions
        .newest(project)
        .await?
        .ok_or(ChangesRefusal::Outdated)?;
    if newest.version != approved.version || newest.hash != approved.hash {
        return Err(ChangesRefusal::Outdated);
    }
    let mut work = store.begin(project).await?;
    store
        .approve(&mut work, (project, person), approved, &newest.uses)
        .await?;
    recorder
        .record_changes(&mut work, (project, person))
        .await?;
    work.commit().await?;
    Ok(())
}

/// What the project's admins approved: the values of every Grant not revoked, oldest first, which
/// a version's changes are measured against.
pub async fn approved(
    store: &impl GovernanceStore,
    project: &ProjectId,
) -> Result<Vec<Use>, StoreError> {
    Ok(store
        .live(project)
        .await?
        .into_iter()
        .filter_map(|kept| kept.values)
        .collect())
}

/// Every Grant not revoked, and whether each applies to the newest version.
pub async fn grants(
    store: &impl GovernanceStore,
    versions: &impl Versions,
    project: &ProjectId,
) -> Result<Vec<GrantView>, StoreError> {
    let newest = versions.newest(project).await?;
    let declared = newest.as_ref().map(|newest| newest.uses.as_slice());
    Ok(store
        .live(project)
        .await?
        .into_iter()
        .map(|kept| GrantView {
            applies: applies(kept.values.as_ref(), declared),
            kept,
        })
        .collect())
}

/// Where `tool`'s call of `endpoint` stands, read as part of `work`: allowed only by a Grant that
/// applies and names that very endpoint; refused for the revocation of its Grant when that ended
/// it.
pub async fn standing(
    (store, versions): (&impl GovernanceStore, &impl Versions),
    work: &mut Work,
    tool: &ToolName,
    endpoint: &Endpoint,
) -> Result<Standing, StoreError> {
    let use_of = UseOf {
        tool,
        connector: &endpoint.connector,
        endpoint: &endpoint.name,
    };
    let (live, revoked) = store.grant_of(work, use_of).await?;
    let Some(kept) = live else {
        return Ok(revoked.map_or(Standing::Missing, |grant| Standing::Revoked(grant.into())));
    };
    let newest = versions.newest_in(work).await?;
    let declared = newest.as_ref().map(|newest| newest.uses.as_slice());
    if applies(kept.values.as_ref(), declared) && kept.grant.endpoint == *endpoint {
        Ok(Standing::Applies)
    } else {
        Ok(Standing::Missing)
    }
}

/// The endpoint `name` of `connector` as `tool` uses it, and where its Grant stands, read as part of
/// `work`; `None` when the tool does not use it. The newest version says what the tool uses; a
/// project with no version, which only a fixture has, uses what its live Grants allow.
pub async fn called(
    (store, versions): (&impl GovernanceStore, &impl Versions),
    work: &mut Work,
    tool: &ToolName,
    (connector, name): (&str, &str),
) -> Result<Option<Called>, StoreError> {
    let endpoint = if let Some(newest) = versions.newest_in(work).await? {
        newest
            .uses
            .into_iter()
            .find(|each| {
                each.tool == *tool
                    && each.endpoint.connector == connector
                    && each.endpoint.name == name
            })
            .map(|each| each.endpoint)
    } else {
        let use_of = UseOf {
            tool,
            connector,
            endpoint: name,
        };
        let (live, _) = store.grant_of(work, use_of).await?;
        live.map(|kept| kept.grant.endpoint)
    };
    let Some(endpoint) = endpoint else {
        return Ok(None);
    };
    let standing = standing((store, versions), work, tool, &endpoint).await?;
    Ok(Some((endpoint, standing)))
}

/// Every endpoint a Grant of `tool` approved as a write, revoked ones included, read as part of
/// `work`.
pub async fn writes(
    store: &impl GovernanceStore,
    work: &mut Work,
    tool: &ToolName,
) -> Result<Vec<Endpoint>, StoreError> {
    store.writes(work, tool).await
}

/// Each tool with a live Grant through `connector`, whose runs need its credential.
pub async fn tools_through(
    store: &impl GovernanceStore,
    project: &ProjectId,
    connector: &str,
) -> Result<Vec<ToolName>, StoreError> {
    let mut tools: Vec<ToolName> = Vec::new();
    for kept in store.live(project).await? {
        if kept.grant.endpoint.connector == connector && !tools.contains(&kept.tool) {
            tools.push(kept.tool);
        }
    }
    Ok(tools)
}
