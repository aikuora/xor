//! What tenancy needs from outside: where operators, projects and credentials are kept, the record
//! of what an operator makes, identity, which knows each project's people, and `vault`, which keeps
//! each project's key and every client secret sealed for it.

use std::future::Future;

use protocol::{ProjectKey, Sealed};

use crate::database::{StoreError, Work};
use crate::ids::{DeployCredentialId, InvitationId, OperatorId, PersonId, ProjectId};
pub use crate::vault::VaultError;

use super::domain::{
    App, AppRefusal, AppSecret, NewProject, Provider, ProviderClient, SecretState,
};

/// A project just made: its id, and the token of its first project admin's invitation, shown once;
/// a team project has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Created {
    pub project: ProjectId,
    pub invitation_token: Option<String>,
}

/// A deploy credential just made: its secret, shown once, and when it expires (RFC 3339, UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeployCredential {
    pub secret: String,
    pub expires_at: String,
}

/// What an operator made, as the record keeps it: a project, or a deploy credential with the
/// person it deploys for, if it names one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Made<'a> {
    Project,
    DeployCredential(Option<&'a PersonId>),
}

/// The record of what an operator makes.
pub trait Recorder: Sync {
    /// Records, as part of `work`, that `operator` made what `made` names in `project`, so the
    /// entry commits with it.
    fn record_made(
        &self,
        work: &mut Work,
        project: &ProjectId,
        made: (Made<'_>, &OperatorId),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// Identity, which knows the people of each project by the issuer that vouched for them and their
/// subject there.
pub trait People: Sync {
    /// The person `issuer` vouched for as `subject` in `project`, found or added as part of `work`.
    fn person(
        &self,
        work: &mut Work,
        project: &ProjectId,
        person: (&str, &str),
    ) -> impl Future<Output = Result<PersonId, StoreError>> + Send;
}

/// A trusted provider's row, held by the claim alone until it issues a ticket or settles, so two
/// requests about the same secret never interleave; dropping it changes nothing.
pub trait Claim: Send {
    /// Keeps a fresh random ticket to seal the provider's secret, in place of any earlier one.
    fn issue_ticket(self) -> impl Future<Output = Result<String, StoreError>> + Send;

    /// Spends the ticket, and marks the secret stored when `stored`.
    fn settle(self, stored: bool) -> impl Future<Output = Result<(), StoreError>> + Send;
}

pub trait TenancyStore: Sync {
    type Claim: Claim;

    /// Makes the first operator's credential, unless one exists; its secret, shown once.
    fn make_first_operator(
        &self,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;

    /// The operator whose credential `secret` is.
    fn operator(
        &self,
        secret: &str,
    ) -> impl Future<Output = Result<Option<OperatorId>, StoreError>> + Send;

    /// Makes `project` for `operator`, with its trusted identity providers and, unless the team
    /// governs it, the invitation of its first project admin, as part of a work in the new project,
    /// which its caller commits.
    fn create_project(
        &self,
        operator: &OperatorId,
        project: &NewProject,
    ) -> impl Future<Output = Result<(Work, Created), StoreError>> + Send;

    /// Whether `project` exists and `operator` made it.
    fn made_by(
        &self,
        project: &ProjectId,
        operator: &OperatorId,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// A work of `project`, for writes that commit with their record entry.
    fn begin(&self, project: &ProjectId) -> impl Future<Output = Result<Work, StoreError>> + Send;

    /// Makes, as part of `work`, a credential that lets a builder deploy the project `made` names
    /// for the seconds it names, naming the person it deploys for, if any.
    fn make_deploy_credential(
        &self,
        work: &mut Work,
        made: (&ProjectId, i32),
        person: Option<&PersonId>,
    ) -> impl Future<Output = Result<DeployCredential, StoreError>> + Send;

    /// The deploy credential of `project` whose secret is `secret`, while it has not expired: its
    /// id, and the person it names, if any; one of another project is not found, since the query
    /// runs inside `project`.
    fn deploy_credential(
        &self,
        project: &ProjectId,
        secret: &str,
    ) -> impl Future<Output = Result<Option<(DeployCredentialId, Option<PersonId>)>, StoreError>> + Send;

    /// The name the operator gave `project`; `None` for a project that does not exist.
    fn project_name(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<String>, StoreError>> + Send;

    /// How many project admins `project` has: each claimed one of a team project, and each invited
    /// one of any other.
    fn project_admins(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    /// Where the client secret of `project`'s provider `issuer` stands, with that provider held
    /// until the claim ends; `None` when the project does not trust `issuer`.
    fn claim(
        &self,
        project: &ProjectId,
        issuer: &str,
    ) -> impl Future<Output = Result<Option<(SecretState, Self::Claim)>, StoreError>> + Send;

    /// The client of `project`'s provider `issuer`; `None` when the project does not trust it.
    fn client(
        &self,
        project: &ProjectId,
        issuer: &str,
    ) -> impl Future<Output = Result<Option<ProviderClient>, StoreError>> + Send;

    /// The issuers `project` trusts, in order; none for a project that does not exist.
    fn issuers(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<String>, StoreError>> + Send;

    /// The invitation of `project` whose token is `token`, while no one has redeemed it.
    fn open_invitation(
        &self,
        project: &ProjectId,
        token: &str,
    ) -> impl Future<Output = Result<Option<InvitationId>, StoreError>> + Send;

    /// Names, as part of `work`, the person `issuer` vouched for as `subject` a project admin of
    /// `project` by redeeming `invitation`; `false` when it was already redeemed.
    fn redeem(
        &self,
        work: &mut Work,
        project: &ProjectId,
        invitation: &InvitationId,
        person: (&str, &str),
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// Whether the person `issuer` vouched for as `subject` is a project admin of `project`: by the
    /// team issuer's role claim in a team project, and by a redeemed invitation in any other.
    fn is_project_admin(
        &self,
        project: &ProjectId,
        person: (&str, &str),
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// Whether the builder's team governs `project`; `false` for a project that does not exist.
    fn is_team(&self, project: &ProjectId)
    -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// The engine's team issuer and its client id there, as the operator configured it.
    fn team_issuer(&self) -> Option<&Provider>;

    /// Keeps, as part of `work` in a team project, whether the team issuer's role claim named the
    /// project for the person `issuer` vouched for as `subject`, who exists when it did; an
    /// invitation project keeps nothing.
    fn keep_claim(
        &self,
        work: &mut Work,
        person: (&str, &str),
        names: bool,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Lists `app`, `(issuer, client_id)`, as part of `work`, added by `person`; the secret it is
    /// given, shown once, or why it cannot be added.
    fn add_app(
        &self,
        work: &mut Work,
        project: &ProjectId,
        app: (&str, &str),
        person: &PersonId,
    ) -> impl Future<Output = Result<Result<String, AppRefusal>, StoreError>> + Send;

    /// Deletes `app`, as part of `work`, once no exchange or check of a token traded through it is
    /// under way; `false` when the project does not list it.
    fn remove_app(
        &self,
        work: &mut Work,
        project: &ProjectId,
        app: (&str, &str),
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    /// The apps `project` lists, by issuer then client id.
    fn apps(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<App>, StoreError>> + Send;

    /// Each app of `project` whose client id is the one `presented`, `(client_id, secret)`, at any
    /// of its issuers, with the SHA-256 of its secret and of the secret presented, held as part of
    /// `work` so it is removed only after the work ends.
    fn app_secrets(
        &self,
        work: &mut Work,
        project: &ProjectId,
        presented: (&str, &str),
    ) -> impl Future<Output = Result<Vec<AppSecret>, StoreError>> + Send;

    /// The first whole second, since the Unix epoch, from when `app` was added, held as part of
    /// `work` so it is removed only after the work ends; `None` when the project does not list it.
    fn app_added(
        &self,
        work: &mut Work,
        project: &ProjectId,
        app: (&str, &str),
    ) -> impl Future<Output = Result<Option<i64>, StoreError>> + Send;
}

/// `vault`, the credential store: it makes each project's key and stores sealed client secrets,
/// which `conductor` passes on unopened.
pub trait CredentialStore: Sync {
    /// The project's public key for sealing, and its id, made on the project's first ask.
    fn project_key(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<ProjectKey, VaultError>> + Send;

    /// Stores `sealed` as the client secret of `project`'s provider `issuer`.
    fn store_client_secret(
        &self,
        project: &ProjectId,
        issuer: &str,
        sealed: &Sealed,
    ) -> impl Future<Output = Result<(), VaultError>> + Send;
}
