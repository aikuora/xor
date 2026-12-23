//! Deploys' use cases: uploading a version, reading how it went and which model providers need a
//! key, handing out its build, keeping the component it built and its verdict, answering a version's
//! component, and what the newest version declares and asks a project admin to approve.

use crate::database::{StoreError, Work};
use crate::governance::Newest;
use crate::ids::{ProjectId, VersionId};

use super::domain::{
    Agent, BUNDLE_MAX_BYTES, BuildRefusal, Change, KeyState, Manifest, Model, ModelProvider,
    Provider, Tool, VersionState, parse, running, uses, waiting,
};
pub use super::ports::Listed;
use super::ports::{
    Approvals, Build, DeployAccess, DeploysStore, Finished, Finishing, Happened, Kept, ModelKeys,
    Recorder,
};

/// How many versions the console's list of versions holds at most: the newest ones.
pub const VERSIONS_LISTED: u32 = 100;

#[derive(Debug, thiserror::Error)]
pub enum DeployError {
    #[error("no valid deploy credential for this project")]
    Unauthorized,
    #[error("no such version")]
    NotFound,
    #[error("the bundle is larger than {BUNDLE_MAX_BYTES} bytes")]
    TooLarge,
    #[error(transparent)]
    Store(#[from] StoreError),
}

#[derive(Debug, thiserror::Error)]
pub enum FinishError {
    #[error("the version is not building")]
    NotBuilding,
    #[error("the component kept for the version is not the one the build reported")]
    OtherComponent,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// What a build reported when its manifest was read twice alike: the manifest's text, and the
/// SHA-256 of the component it was read from, in lowercase hexadecimal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub manifest: String,
    pub component_sha256: String,
}

/// A version as the deploy API answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionView {
    pub number: u32,
    pub state: VersionState,
    pub refusal: Option<String>,
    pub changes: Vec<Change>,
    pub project_admins: u32,
    pub model_providers: Vec<ModelProvider>,
}

async fn allowed(
    access: &impl DeployAccess,
    project: &ProjectId,
    secret: &str,
) -> Result<(), DeployError> {
    if access.allowed(project, secret).await? {
        Ok(())
    } else {
        Err(DeployError::Unauthorized)
    }
}

/// Adds a version of `project` from its bundle, for the bearer of a deploy credential of that
/// project, recorded deployed in the transaction that adds it; its number.
pub async fn upload(
    (store, access, recorder): (&impl DeploysStore, &impl DeployAccess, &impl Recorder),
    project: &ProjectId,
    secret: &str,
    bundle: &str,
) -> Result<u32, DeployError> {
    allowed(access, project, secret).await?;
    if bundle.len() > BUNDLE_MAX_BYTES {
        return Err(DeployError::TooLarge);
    }
    let (mut work, (version, number)) = store.add_version(project, bundle).await?;
    let deployed = (Happened::Deployed, &version);
    recorder
        .record_version(&mut work, project, deployed)
        .await?;
    work.commit().await?;
    Ok(number)
}

/// Version `number` of `project`, with how many project admins the project has and each model
/// provider it declares, with whether its key is entered.
pub async fn read_version(
    (store, access, keys): (&impl DeploysStore, &impl DeployAccess, &impl ModelKeys),
    project: &ProjectId,
    secret: &str,
    number: u32,
) -> Result<VersionView, DeployError> {
    allowed(access, project, secret).await?;
    let stored = store
        .version(project, number)
        .await?
        .ok_or(DeployError::NotFound)?;
    let declared = match &stored.manifest {
        // A kept manifest followed the format when it was kept.
        Some(text) => parse(text).map_err(StoreError::Unknown)?.providers,
        None => Vec::new(),
    };
    let mut model_providers = Vec::with_capacity(declared.len());
    for provider in declared {
        let entered = keys.entered(project, &provider.name, provider.kind).await?;
        model_providers.push(ModelProvider {
            name: provider.name,
            kind: provider.kind,
            key: if entered {
                KeyState::Entered
            } else {
                KeyState::Needed
            },
        });
    }
    Ok(VersionView {
        number,
        state: stored.state,
        refusal: stored.refusal,
        changes: stored.changes,
        project_admins: access.project_admins(project).await?,
        model_providers,
    })
}

/// The oldest version of `project` still building.
pub async fn next_build(
    store: &impl DeploysStore,
    project: &ProjectId,
) -> Result<Option<Build>, StoreError> {
    store.next_build(project).await
}

/// Keeps how `version`'s build ended: the manifest `sandbox` read, which is refused unless it
/// follows the project format, or why the build refused it. A kept manifest is measured against
/// what the project's admins approved for the changes that wait, and makes the version active only
/// if the component kept for it has the SHA-256 the build reported; otherwise the version still
/// builds, so it is handed out again. How it ended is recorded in the transaction that keeps it.
pub async fn finish_build(
    (store, approvals, recorder): (&impl DeploysStore, &impl Approvals, &impl Recorder),
    project: &ProjectId,
    version: &VersionId,
    reported: Result<Built, String>,
) -> Result<(), FinishError> {
    if !store.building(project, version).await? {
        return Err(FinishError::NotBuilding);
    }
    let (finished, happened) = finished(approvals, project, reported).await?;
    match store.finish(project, version, &finished).await? {
        (mut work, Finishing::Kept) => {
            let ended = (happened, version);
            recorder.record_version(&mut work, project, ended).await?;
            work.commit().await?;
            Ok(())
        }
        (_, Finishing::NotBuilding) => Err(FinishError::NotBuilding),
        (_, Finishing::OtherComponent) => Err(FinishError::OtherComponent),
    }
}

/// How the build `reported` ended, as it is kept and as the record keeps it: refused by the build,
/// or for a manifest that does not follow the project format, or active with the changes that wait.
async fn finished(
    approvals: &impl Approvals,
    project: &ProjectId,
    reported: Result<Built, String>,
) -> Result<(Finished, Happened), StoreError> {
    let read = reported
        .map_err(|reason| (BuildRefusal::Build, reason))
        .and_then(|built| match parse(&built.manifest) {
            Ok(manifest) => Ok((built, manifest)),
            Err(reason) => Err((BuildRefusal::Manifest, reason)),
        });
    Ok(match read {
        Err((code, reason)) => (Finished::Refused(reason), Happened::Refused(code)),
        Ok((built, manifest)) => (
            Finished::Active {
                changes: waiting(&approvals.approved(project).await?, &manifest),
                manifest: built.manifest,
                component_sha256: built.component_sha256,
            },
            Happened::Built,
        ),
    })
}

/// Stores `component`, the one `version`'s build compiled, replacing any it sent before, only
/// while the version builds.
pub async fn keep_component(
    store: &impl DeploysStore,
    project: &ProjectId,
    version: &VersionId,
    component: &[u8],
) -> Result<(), FinishError> {
    if store.keep_component(project, version, component).await? {
        Ok(())
    } else {
        Err(FinishError::NotBuilding)
    }
}

/// The component `version`'s build kept, once the version is active: the only one its runs load.
pub async fn version_component(
    store: &impl DeploysStore,
    project: &ProjectId,
    version: &VersionId,
) -> Result<Option<Vec<u8>>, StoreError> {
    store.component(project, version).await
}

/// The SHA-256 of the component `version`'s build kept, in lowercase hexadecimal, if it kept one,
/// read as part of `work`.
pub async fn kept_component(
    store: &impl DeploysStore,
    work: &mut Work,
    version: &VersionId,
) -> Result<Option<String>, StoreError> {
    store.component_sha256(work, version).await
}

/// The project's newest active version, and each tool's use of each endpoint it declares.
pub async fn newest_uses(
    store: &impl DeploysStore,
    project: &ProjectId,
) -> Result<Option<Newest>, StoreError> {
    store.newest(project).await?.map(newest_of).transpose()
}

/// As `newest_uses`, read as part of `work`.
pub async fn newest_uses_in(
    store: &impl DeploysStore,
    work: &mut Work,
) -> Result<Option<Newest>, StoreError> {
    store.newest_in(work).await?.map(newest_of).transpose()
}

/// The description the builder wrote for `tool` in the project's newest active version, read as
/// part of `work`; `None` when that version declares no such tool, or none is active.
pub async fn newest_description_in(
    store: &impl DeploysStore,
    work: &mut Work,
    tool: &str,
) -> Result<Option<String>, StoreError> {
    let Some(kept) = store.newest_in(work).await? else {
        return Ok(None);
    };
    // A kept manifest followed the format when it was kept.
    let manifest = parse(&kept.manifest).map_err(StoreError::Unknown)?;
    Ok(manifest
        .tools
        .into_iter()
        .find(|declared| declared.name == tool)
        .map(|declared| declared.description))
}

/// A kept version, with each tool's use of each endpoint its manifest declares.
fn newest_of(kept: Kept) -> Result<Newest, StoreError> {
    // A kept manifest followed the format when it was kept.
    let manifest = parse(&kept.manifest).map_err(StoreError::Unknown)?;
    Ok(Newest {
        version: kept.version,
        hash: kept.hash,
        uses: uses(&manifest),
    })
}

/// The project's newest active version, with its manifest read into the project format.
async fn newest_manifest(
    store: &impl DeploysStore,
    project: &ProjectId,
) -> Result<Option<(Kept, Manifest)>, StoreError> {
    let Some(kept) = store.newest(project).await? else {
        return Ok(None);
    };
    // A kept manifest followed the format when it was kept.
    let manifest = parse(&kept.manifest).map_err(StoreError::Unknown)?;
    Ok(Some((kept, manifest)))
}

/// An agent of the project's newest active version, with the model it runs on, that model's
/// provider, and the tools it offers, in the order it lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewestAgent {
    pub version: VersionId,
    pub agent: Agent,
    pub model: Model,
    pub provider: Provider,
    pub tools: Vec<Tool>,
}

/// The agent `name` of the project's newest active version; `None` when no active version declares
/// it.
pub async fn newest_agent(
    store: &impl DeploysStore,
    project: &ProjectId,
    name: &str,
) -> Result<Option<NewestAgent>, StoreError> {
    let Some((kept, manifest)) = newest_manifest(store, project).await? else {
        return Ok(None);
    };
    Ok(
        running(&manifest, name).map(|(agent, model, provider)| NewestAgent {
            version: kept.version,
            tools: offered(&manifest, agent),
            agent: agent.clone(),
            model: model.clone(),
            provider: provider.clone(),
        }),
    )
}

/// The tools `agent` offers, as `manifest` declares them, in the order the agent lists them.
fn offered(manifest: &Manifest, agent: &Agent) -> Vec<Tool> {
    agent
        .tools
        .iter()
        .filter_map(|name| manifest.tools.iter().find(|tool| tool.name == *name))
        .cloned()
        .collect()
}

/// The model providers the project's newest active version declares, by name and kind; none while
/// no version is active.
pub async fn newest_providers(
    store: &impl DeploysStore,
    project: &ProjectId,
) -> Result<Vec<protocol::ModelProvider>, StoreError> {
    let declared = newest_manifest(store, project)
        .await?
        .map_or_default(|(_, manifest)| manifest.providers);
    Ok(declared
        .into_iter()
        .map(|provider| protocol::ModelProvider {
            name: provider.name,
            kind: provider.kind,
        })
        .collect())
}

/// The version that waits for a project admin, as the console shows it: the project's newest
/// active version, the changes it makes to what was approved, and its tools as deployed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaitingView {
    pub version: VersionId,
    pub number: u32,
    pub hash: String,
    pub changes: Vec<Change>,
    pub tools: Vec<Tool>,
}

/// What waits for a project admin of `project` now; `None` while it has no active version.
pub async fn waiting_changes(
    store: &impl DeploysStore,
    approvals: &impl Approvals,
    project: &ProjectId,
) -> Result<Option<WaitingView>, StoreError> {
    let Some((kept, manifest)) = newest_manifest(store, project).await? else {
        return Ok(None);
    };
    Ok(Some(WaitingView {
        version: kept.version,
        number: kept.number,
        hash: kept.hash,
        changes: waiting(&approvals.approved(project).await?, &manifest),
        tools: manifest.tools,
    }))
}

/// The project's newest versions, newest first, each with the changes it waited on.
pub async fn versions(
    store: &impl DeploysStore,
    project: &ProjectId,
) -> Result<Vec<Listed>, StoreError> {
    store.versions(project, VERSIONS_LISTED).await
}

/// The projects with work waiting, so `sandbox` starts a process for each.
pub async fn projects_with_work(store: &impl DeploysStore) -> Result<Vec<ProjectId>, StoreError> {
    store.projects_with_work().await
}
