//! Identity's use cases: the issuers a person may sign in through, starting a sign-in, finding a
//! request's project admin by the session cookie, signing out, the provider's callback, admin
//! acts, and the token exchange with the check of its platform tokens.

mod acts;
mod callback;
mod tokens;

pub use acts::{PerformRefusal, ask, perform};
pub use callback::{CallbackRefusal, Landing, Returned, callback};
pub use tokens::{
    ActingError, Caller, EndUser, ExchangeError, Issuing, TokenPorts, end_user, exchange, revoke,
};

use crate::database::StoreError;
use crate::ids::{PersonId, ProjectId};

use super::domain::{Address, Cookie, Lifetime, Purpose, SIGN_IN_SECONDS};
pub use super::ports::ApprovalMade;
use super::ports::{
    ClientRefusal, EgressError, IdentityStore, NewSignIn, Providers, Refusals, RelyingParty,
    Request, Session, Tenants,
};

/// The ports identity's use cases need, apart so each takes them as one.
pub struct Ports<'a, S, P, R, T, F> {
    pub store: &'a S,
    pub providers: &'a P,
    pub relying: &'a R,
    pub tenants: &'a T,
    pub refusals: &'a F,
}

/// Where console is served and how long its sessions last, as the operator configured them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Console {
    pub address: Address,
    pub lifetime: Lifetime,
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
pub enum SessionRefusal {
    #[error("no session of this project's console; sign in")]
    Missing,
    #[error("only a project admin of the project uses its console")]
    NotAdmin,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// A project admin of `project`, in a session that has not expired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admin {
    pub project: ProjectId,
    pub session: Session,
}

impl Admin {
    /// The person acting, as a project admin of the project.
    pub fn person(&self) -> &PersonId {
        &self.session.person.id
    }
}

/// Every approval of a version's changes made in `project`, oldest first, so each version shows who
/// approved it and when.
pub async fn approvals(
    store: &impl IdentityStore,
    project: &ProjectId,
) -> Result<Vec<ApprovalMade>, StoreError> {
    store.approvals(project).await
}

/// The issuers a person may sign in to `project`'s console through.
pub async fn providers(
    tenants: &impl Tenants,
    project: &ProjectId,
) -> Result<Vec<String>, StoreError> {
    tenants.issuers(project).await
}

/// Starts a sign-in at `project`'s provider `issuer`, redeeming the invitation whose token is
/// `invitation` when one is given.
pub async fn start<S: IdentityStore, P: Providers, R: RelyingParty, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    project: &ProjectId,
    issuer: &str,
    invitation: Option<&str>,
) -> Result<Started, StartRefusal> {
    let purpose = match invitation {
        Some(token) => Purpose::Redeem(
            ports
                .tenants
                .open_invitation(project, token)
                .await?
                .ok_or(StartRefusal::Invitation)?,
        ),
        None => Purpose::SignIn,
    };
    begin(ports, console, project, issuer, &purpose).await
}

/// Keeps a sign-in for `purpose` and builds its authorization request at the provider's endpoint,
/// which `egress` answers; a provider `egress` answers without one, believed only for its key set,
/// is refused as one that cannot be believed.
async fn begin<S: IdentityStore, P: Providers, R: RelyingParty, T: Tenants, F: Refusals>(
    ports: &Ports<'_, S, P, R, T, F>,
    console: &Console,
    project: &ProjectId,
    issuer: &str,
    purpose: &Purpose,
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
    let redirect_uri = console.address.callback();
    let request = Request {
        issuer,
        client_id: &client_id,
        authorization_endpoint: &authorization_endpoint,
        redirect_uri: &redirect_uri,
        reauthenticate: matches!(purpose, Purpose::Reauthenticate { .. }),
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

/// The project admin whose session `cookie` holds, in `project` only: a cookie of another project,
/// or one whose project was changed, finds no one. The role is checked again on every request.
pub async fn admin(
    store: &impl IdentityStore,
    tenants: &impl Tenants,
    project: &ProjectId,
    cookie: Option<Cookie>,
) -> Result<Admin, SessionRefusal> {
    let cookie = cookie
        .filter(|cookie| cookie.project == *project)
        .ok_or(SessionRefusal::Missing)?;
    let session = store
        .session(&cookie)
        .await?
        .ok_or(SessionRefusal::Missing)?;
    let person = (
        session.person.issuer.as_str(),
        session.person.subject.as_str(),
    );
    if !tenants.is_admin(project, person).await? {
        return Err(SessionRefusal::NotAdmin);
    }
    Ok(Admin {
        project: project.clone(),
        session,
    })
}

/// Ends `admin`'s session, so its cookie opens nothing, copied or not.
pub async fn sign_out(store: &impl IdentityStore, admin: &Admin) -> Result<(), StoreError> {
    store.end_session(&admin.project, &admin.session.id).await
}
