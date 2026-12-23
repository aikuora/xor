//! Identity's use cases: the issuers a person may sign in through, the provider's callback, admin
//! acts, the token exchange with the check of its platform tokens, and a governance client's
//! sign-in, code and governance tokens, which name a request's project admin.

mod acts;
mod callback;
mod governing;
mod signed_in;
mod tokens;

pub use acts::{PerformRefusal, Proof, ask, perform};
pub use callback::{CallbackRefusal, Completed, Returned, callback};
pub use governing::{
    Authorize, Governing, TokenRefusal, authorize, governor, sign_out_governance, trade,
};
pub use tokens::{
    ActingError, Caller, EndUser, ExchangeError, Issuing, TokenPorts, end_user, exchange, revoke,
};

use crate::database::{StoreError, Work};
use crate::ids::{GovernanceTokenId, PersonId, ProjectId};

use super::domain::{Address, Cookie, Purpose, SIGN_IN_SECONDS};
pub use super::ports::ApprovalMade;
use super::ports::{
    Binding, ClientRefusal, EgressError, IdentityStore, NewSignIn, Person, Providers, Refusals,
    RelyingParty, Request, Tenants,
};

/// The ports identity's use cases need, apart so each takes them as one.
pub struct Ports<'a, S, P, R, T, F> {
    pub store: &'a S,
    pub providers: &'a P,
    pub relying: &'a R,
    pub tenants: &'a T,
    pub refusals: &'a F,
}

/// Why a sign-in does not start.
#[derive(Debug, thiserror::Error)]
pub enum StartRefusal {
    #[error("the project does not trust `{0}`")]
    Untrusted(String),
    #[error("no one signs in through `{0}`: its client secret is not stored")]
    NotStored(String),
    #[error("no such invitation, or it was already redeemed")]
    Invitation,
    #[error("name the issuer: the project trusts more than one, or none")]
    NoIssuer,
    #[error("no act of this client waits for a sign-in")]
    Act,
    #[error("the provider cannot be reached now")]
    Provider,
    #[error("the credential store cannot be reached now")]
    Vault,
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<ClientRefusal> for StartRefusal {
    fn from(refusal: ClientRefusal) -> Self {
        match refusal {
            ClientRefusal::Untrusted(issuer) => Self::Untrusted(issuer),
            ClientRefusal::NotStored(issuer) => Self::NotStored(issuer),
            ClientRefusal::Store(error) => Self::Store(error),
        }
    }
}

/// A sign-in started: where to send the browser, and the value of its sign-in cookie.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub authorization_url: String,
    pub cookie: Cookie,
}

/// Why a request has no project admin.
#[derive(Debug, thiserror::Error)]
pub enum GovernorRefusal {
    #[error("no governance token of this project that counts; sign in")]
    Missing,
    #[error("only a project admin of the project governs it")]
    NotAdmin,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// A project admin of `project`, through a governance token that has not expired: its id, and the
/// client it was issued to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admin {
    pub project: ProjectId,
    pub person: Person,
    pub token: GovernanceTokenId,
    pub client_id: String,
    /// When the token expires, in RFC 3339 in UTC.
    pub expires_at: String,
}

impl Admin {
    /// The person acting, as a project admin of the project.
    pub fn person(&self) -> &PersonId {
        &self.person.id
    }
}

/// Where a sign-in ends, and whom the provider should sign in: a governance client's address and
/// what its request is bound to, and the person it names.
#[derive(Debug, Clone, Copy)]
pub struct Ending<'a> {
    pub client: &'a Binding,
    pub login_hint: Option<&'a str>,
}

/// Every approval of a version's changes made in `project`, oldest first, so each version shows who
/// approved it and when.
pub async fn approvals(
    store: &impl IdentityStore,
    project: &ProjectId,
) -> Result<Vec<ApprovalMade>, StoreError> {
    store.approvals(project).await
}

/// The person `issuer` vouched for as `subject` in `project`, found by both together or added the
/// first time as part of `work`, as a sign-in finds them: their id.
pub async fn find_person(
    store: &impl IdentityStore,
    work: &mut Work,
    project: &ProjectId,
    person: (&str, &str),
) -> Result<PersonId, StoreError> {
    Ok(store.person(work, project, person).await?.id)
}

/// The issuers a project admin of `project` signs in through.
pub async fn providers(
    tenants: &impl Tenants,
    project: &ProjectId,
) -> Result<Vec<String>, StoreError> {
    tenants.issuers(project).await
}

/// Keeps a sign-in for `purpose`, ending as `ending` says, and builds its authorization request at
/// the provider's endpoint, which `egress` answers; a provider `egress` answers without one,
/// believed only for its key set, is refused as one that cannot be believed.
async fn begin<S: IdentityStore, P: Providers, R: RelyingParty, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    address: &Address,
    (project, issuer): (&ProjectId, &str),
    purpose: &Purpose,
    ending: Ending<'_>,
) -> Result<Started, StartRefusal> {
    let client_id = ports.tenants.client(project, issuer).await?;
    let discovered = ports
        .providers
        .discover(issuer, None)
        .await
        .map_err(|_: EgressError| StartRefusal::Provider)?;
    let authorization_endpoint = discovered
        .authorization_endpoint
        .ok_or(StartRefusal::Provider)?;
    let redirect_uri = address.callback();
    let request = Request {
        issuer,
        client_id: &client_id,
        authorization_endpoint: &authorization_endpoint,
        redirect_uri: &redirect_uri,
        reauthenticate: purpose.reauthenticates(),
        login_hint: ending.login_hint,
    };
    let authorization = ports
        .relying
        .authorization(&request)
        .map_err(|_| StartRefusal::Provider)?;
    let sign_in = NewSignIn {
        issuer,
        state: &authorization.state,
        nonce: &authorization.nonce,
        verifier: &authorization.verifier,
        purpose,
        client: ending.client,
    };
    let secret = ports
        .store
        .start_sign_in(project, sign_in, SIGN_IN_SECONDS)
        .await?;
    Ok(Started {
        authorization_url: authorization.url,
        cookie: Cookie {
            project: project.clone(),
            secret,
        },
    })
}
