//! The apps a project trusts: added and removed as a project admin's acts, listed for the
//! governance API, and known at a token exchange by the secret each was given.

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId};

use super::super::domain::{App, AppRefusal, AppSecret};
use super::super::ports::TenancyStore;

/// Lists the app `(issuer, client_id)` for `project`, as part of `work`, added by `person`; the
/// secret it is given, shown only now, or why it cannot be added.
pub async fn add_app(
    store: &impl TenancyStore,
    work: &mut Work,
    (project, person): (&ProjectId, &PersonId),
    app: (&str, &str),
) -> Result<Result<String, AppRefusal>, StoreError> {
    store.add_app(work, project, app, person).await
}

/// Removes the app `(issuer, client_id)` from `project`, as part of `work`, so every token traded
/// through it stops; `false` when the project does not list it.
pub async fn remove_app(
    store: &impl TenancyStore,
    work: &mut Work,
    project: &ProjectId,
    app: (&str, &str),
) -> Result<bool, StoreError> {
    store.remove_app(work, project, app).await
}

/// The issuers whose apps `project` lists: its own trusted providers, where its end users sign in,
/// which a team project keeps apart from the team issuer its project admins sign in at.
pub async fn app_issuers(
    store: &impl TenancyStore,
    project: &ProjectId,
) -> Result<Vec<String>, StoreError> {
    store.issuers(project).await
}

/// The apps `project` lists, by issuer then client id.
pub async fn apps(store: &impl TenancyStore, project: &ProjectId) -> Result<Vec<App>, StoreError> {
    store.apps(project).await
}

/// The app whose client id and secret an exchange presented, held until `work` ends; `None` when
/// the project lists no app with that client id, or none was given that secret. Every app with the
/// client id is compared, so the time taken says nothing of which one matched.
pub async fn authenticated_app(
    store: &impl TenancyStore,
    work: &mut Work,
    project: &ProjectId,
    presented: (&str, &str),
) -> Result<Option<AppSecret>, StoreError> {
    let secrets = store.app_secrets(work, project, presented).await?;
    let mut found = None;
    for secret in secrets {
        if secret.matches() && found.is_none() {
            found = Some(secret);
        }
    }
    Ok(found)
}

/// The first whole second, since the Unix epoch, from when the app `(issuer, client_id)` was added
/// to `project`, held until `work` ends; `None` once it is removed.
pub async fn app_added(
    store: &impl TenancyStore,
    work: &mut Work,
    project: &ProjectId,
    app: (&str, &str),
) -> Result<Option<i64>, StoreError> {
    store.app_added(work, project, app).await
}
