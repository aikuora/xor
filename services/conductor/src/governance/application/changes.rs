//! A version's changes, approved by a project admin: each tool's use of each endpoint the newest
//! version declares becomes a Grant with its values, so what the next version keeps carries over
//! and what it changes waits again, unless the review setting refuses the approval or keeps it as
//! the version's review. And where a tool's call of one endpoint stands.

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId, VersionId};

use std::collections::BTreeSet;

use super::super::domain::{
    Approved, Effect, Endpoint, Held, Newest, Passing, ReviewRefusal, Standing, ToolName, Use,
    applies, judge,
};
use super::super::ports::{
    ApprovalRecorder, GovernanceStore, Kept, ReviewRecorder, ReviewStore, UseOf, Versions,
};

/// A tool's use of an endpoint: the endpoint, whether it reads or writes, the facts it declares to
/// travel in the body, and where its Grant stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Called {
    pub endpoint: Endpoint,
    pub effect: Effect,
    /// The names of the facts the endpoint declares in the body; `None` for a project with no
    /// version, which only a fixture is, whose Grant was kept without a declaration.
    pub body_facts: Option<BTreeSet<String>>,
    pub standing: Standing,
}

/// The facts `used` declares to travel in the body.
fn body_facts(used: &Use) -> BTreeSet<String> {
    used.facts
        .iter()
        .filter(|(_, travels)| travels.as_str() == "body")
        .map(|(name, _)| name.clone())
        .collect()
}

#[derive(Debug, thiserror::Error)]
pub enum ChangesRefusal {
    #[error(
        "the version is not the project's newest, or its manifest is not the one shown; approve the newest"
    )]
    Outdated,
    #[error(transparent)]
    Review(#[from] ReviewRefusal),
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
/// together with the record of the approval. While the review setting requires a review, the
/// person who deployed the version is refused, and the first approval of a version whose deploy
/// named no one is kept as its review, recorded, and passes nothing; a refusal is recorded too.
/// Approvals of a project's changes and changes of its setting happen one after the other.
pub async fn approve_changes(
    store: &(impl GovernanceStore + ReviewStore),
    versions: &impl Versions,
    recorder: &(impl ApprovalRecorder + ReviewRecorder),
    (project, person): (&ProjectId, &PersonId),
    approved: &Approved,
) -> Result<Passing, ChangesRefusal> {
    let mut work = store.begin(project).await?;
    store.hold_review(&mut work, project).await?;
    let newest = versions
        .newest_in(&mut work)
        .await?
        .ok_or(ChangesRefusal::Outdated)?;
    if newest.version != approved.version || newest.hash != approved.hash {
        return Err(ChangesRefusal::Outdated);
    }
    let (required, reviewed_by) = judged(store, &mut work, approved).await?;
    let held = Held {
        required,
        deployed_by: newest.deployed_by.as_ref(),
        reviewed_by: reviewed_by.as_ref(),
    };
    let passing = match judge(&held, person) {
        Ok(passing) => passing,
        Err(refusal) => {
            let refused = (refusal, &approved.version);
            return Err(refuse(recorder, work, (project, person), refused).await);
        }
    };
    pass(
        (store, recorder),
        work,
        (project, person),
        (&newest, passing),
    )
    .await?;
    Ok(passing)
}

/// Abandons `work` and records that the review setting refused `person` approving the changes of
/// `version` for `refusal`: what approving them answers.
async fn refuse(
    recorder: &impl ReviewRecorder,
    work: Work,
    acting: (&ProjectId, &PersonId),
    (refusal, version): (ReviewRefusal, &VersionId),
) -> ChangesRefusal {
    if let Err(error) = work.abandon().await {
        return error.into();
    }
    match recorder
        .record_review_refused(acting, refusal, Some(version))
        .await
    {
        Ok(()) => refusal.into(),
        Err(error) => error.into(),
    }
}

/// What the review setting judges the changes `approved` names on, read as part of `work`: whether
/// the project requires a review, and who reviewed them, if anyone did.
async fn judged(
    store: &impl ReviewStore,
    work: &mut Work,
    approved: &Approved,
) -> Result<(bool, Option<PersonId>), StoreError> {
    let setting = store.setting_in(work).await?;
    let reviewed_by = store.reviewer_in(work, approved).await?;
    Ok((setting.is_some_and(|setting| setting.required), reviewed_by))
}

/// Writes what `passing` does with the changes of `newest`, as part of `work`, with its record,
/// and commits it: a Grant of each use for an approval, or the version's review.
async fn pass(
    (store, recorder): (
        &(impl GovernanceStore + ReviewStore),
        &(impl ApprovalRecorder + ReviewRecorder),
    ),
    mut work: Work,
    acting: (&ProjectId, &PersonId),
    (newest, passing): (&Newest, Passing),
) -> Result<(), StoreError> {
    let approved = Approved {
        version: newest.version.clone(),
        hash: newest.hash.clone(),
    };
    match passing {
        Passing::Approves => {
            store
                .approve(&mut work, acting, &approved, &newest.uses)
                .await?;
            recorder
                .record_changes(&mut work, acting, &approved.version)
                .await?;
        }
        Passing::Reviews => {
            store.review(&mut work, acting, &approved).await?;
            recorder
                .record_review(&mut work, acting, &approved.version)
                .await?;
        }
    }
    work.commit().await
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

/// The endpoint `name` of `connector` as `tool` uses it, with its effect, the facts it declares in
/// the body and where its Grant stands, read as part of `work`; `None` when the tool does not use
/// it. The newest version says what the tool uses; a project with no version, which only a fixture
/// has, uses what its live Grants allow.
pub async fn called(
    (store, versions): (&impl GovernanceStore, &impl Versions),
    work: &mut Work,
    tool: &ToolName,
    (connector, name): (&str, &str),
) -> Result<Option<Called>, StoreError> {
    let used = if let Some(newest) = versions.newest_in(work).await? {
        newest
            .uses
            .into_iter()
            .find(|each| {
                each.tool == *tool
                    && each.endpoint.connector == connector
                    && each.endpoint.name == name
            })
            .map(|each| (body_facts(&each), each.endpoint, each.effect))
            .map(|(facts, endpoint, effect)| (endpoint, effect, Some(facts)))
    } else {
        let use_of = UseOf {
            tool,
            connector,
            endpoint: name,
        };
        let (live, _) = store.grant_of(work, use_of).await?;
        live.map(|kept| (kept.grant.endpoint, kept.grant.effect, None))
    };
    let Some((endpoint, effect, body_facts)) = used else {
        return Ok(None);
    };
    let standing = standing((store, versions), work, tool, &endpoint).await?;
    Ok(Some(Called {
        endpoint,
        effect,
        body_facts,
        standing,
    }))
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
