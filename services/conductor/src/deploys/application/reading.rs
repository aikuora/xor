//! Reading a version: how its build went, the changes it waited on, how many project admins the
//! project has, which model providers need a key, who deployed it, and what its review still needs.

use crate::database::StoreError;
use crate::governance::Review;
use crate::ids::{PersonId, ProjectId};

use super::super::domain::{Change, KeyState, ModelProvider, VersionState, parse, waiting};
use super::super::ports::{
    Approvals, DeployAccess, DeploysStore, ModelKeys, Reviews, StoredVersion,
};
use super::{DeployError, deployer};

/// A version as the deploy API answers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionView {
    pub number: u32,
    pub state: VersionState,
    pub refusal: Option<String>,
    pub changes: Vec<Change>,
    pub project_admins: u32,
    pub model_providers: Vec<ModelProvider>,
    pub deployed_by: Option<PersonId>,
    pub review: Review,
}

/// The ports reading a version needs: its store, tenancy's answer on deploy credentials and
/// project admins, credentials' on model keys, and governance's on approvals and reviews.
pub type Reading<'a, S, A, K, G> = (&'a S, &'a A, &'a K, &'a G);

/// Version `number` of `project`, with how many project admins the project has, each model
/// provider it declares, with whether its key is entered, who deployed it, and what its review
/// still needs.
pub async fn read_version<S, A, K, G>(
    (store, access, keys, governance): Reading<'_, S, A, K, G>,
    project: &ProjectId,
    secret: &str,
    number: u32,
) -> Result<VersionView, DeployError>
where
    S: DeploysStore,
    A: DeployAccess,
    K: ModelKeys,
    G: Approvals + Reviews,
{
    deployer(access, project, secret).await?;
    let stored = store
        .version(project, number)
        .await?
        .ok_or(DeployError::NotFound)?;
    let review = version_review((store, governance), project, &stored).await?;
    let model_providers = model_providers(keys, project, stored.manifest.as_deref()).await?;
    Ok(VersionView {
        number,
        state: stored.state,
        refusal: stored.refusal,
        changes: stored.changes,
        project_admins: access.project_admins(project).await?,
        model_providers,
        deployed_by: stored.deployed_by,
        review,
    })
}

/// Each model provider `manifest` declares, with whether its key is entered.
async fn model_providers(
    keys: &impl ModelKeys,
    project: &ProjectId,
    manifest: Option<&str>,
) -> Result<Vec<ModelProvider>, StoreError> {
    let declared = match manifest {
        // A kept manifest followed the format when it was kept.
        Some(text) => parse(text).map_err(StoreError::Unknown)?.providers,
        None => Vec::new(),
    };
    let mut providers = Vec::with_capacity(declared.len());
    for provider in declared {
        let entered = keys.entered(project, &provider.name, provider.kind).await?;
        providers.push(ModelProvider {
            name: provider.name,
            kind: provider.kind,
            key: if entered {
                KeyState::Entered
            } else {
                KeyState::Needed
            },
        });
    }
    Ok(providers)
}

/// The review of `stored`, whose changes wait while it is the project's newest active version and
/// they make changes to what was approved.
async fn version_review(
    (store, governance): (&impl DeploysStore, &(impl Approvals + Reviews)),
    project: &ProjectId,
    stored: &StoredVersion,
) -> Result<Review, StoreError> {
    let newest = store.newest(project).await?;
    let waits = match newest {
        Some(kept) if kept.version == stored.id => {
            // A kept manifest followed the format when it was kept.
            let manifest = parse(&kept.manifest).map_err(StoreError::Unknown)?;
            !waiting(&governance.approved(project).await?, &manifest).is_empty()
        }
        _ => false,
    };
    let version = (&stored.id, stored.hash.as_deref());
    governance
        .review(project, version, stored.deployed_by.as_ref(), waits)
        .await
}
