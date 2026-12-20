//! What identity needs from outside: where people, sign-ins, sessions and acts are kept; `egress`,
//! which reaches each OIDC provider; the OIDC relying party, which builds the authorization request
//! and verifies ID tokens; tenancy, which knows each project's providers and project admins; the
//! record, which keeps every refused sign-in and redemption; and the modules each act's effect is
//! performed by.

use std::future::Future;

use protocol::{ProjectKey, Sealed};
use serde_json::{Map, Value};

use crate::database::{StoreError, Work};
use crate::ids::{ActId, InvitationId, PersonId, ProjectId, RevocationId, SessionId, VersionId};
use crate::vault::VaultError;

use super::domain::{Act, ActState, Cookie, Purpose};

/// A sign-in about to start: the provider, what the authorization request made, and its purpose.
pub struct NewSignIn<'a> {
    pub issuer: &'a str,
    pub state: &'a str,
    pub nonce: &'a str,
    pub verifier: &'a str,
    pub purpose: &'a Purpose,
}

/// A sign-in whose callback came back to the browser that started it, now used.
pub struct SignIn {
    pub issuer: String,
    pub nonce: String,
    pub verifier: String,
    pub purpose: Purpose,
}

/// Someone a project knows, by the issuer that vouched for them and their subject there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: PersonId,
    pub issuer: String,
    pub subject: String,
}

/// A console session that has not expired.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub id: SessionId,
    pub person: Person,
    /// When it expires, RFC 3339 in UTC.
    pub expires_at: String,
}

/// What a provider's token response holds that a session keeps; never a refresh token.
// It never derives `Debug`, so its tokens cannot be printed.
pub struct Tokens {
    pub id_token: String,
    pub access_token: Option<String>,
}

/// A version's changes a project admin approved: the version, the person who approved them, and
/// when, in RFC 3339 in UTC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalMade {
    pub version: VersionId,
    pub by: PersonId,
    pub at: String,
}

/// An act just asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAct {
    pub id: ActId,
    pub act: Act,
    pub ticket: Option<String>,
}

/// An act, held by the claim alone until it is reauthenticated or performed, so two requests about
/// it never interleave; dropping it changes nothing.
pub trait ActClaim: Send {
    /// Keeps `auth_time`, when the person authenticated in the sign-in made for the act.
    fn reauthenticated(self, auth_time: i64)
    -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Marks the act performed.
    fn perform(self) -> impl Future<Output = Result<(), StoreError>> + Send;
}

pub trait IdentityStore: Sync {
    type Claim: ActClaim;

    /// Keeps a sign-in of `project` for `seconds`, and the random value of its cookie, made here.
    fn start_sign_in(
        &self,
        project: &ProjectId,
        sign_in: NewSignIn<'_>,
        seconds: u32,
    ) -> impl Future<Output = Result<String, StoreError>> + Send;

    /// The sign-in `cookie` holds, when its `state` is `state`, it has not expired and it was not
    /// used; it is used from now on.
    fn use_sign_in(
        &self,
        cookie: &Cookie,
        state: &str,
    ) -> impl Future<Output = Result<Option<SignIn>, StoreError>> + Send;

    /// A work of `project`, for writes that commit with their record entry.
    fn begin(&self, project: &ProjectId) -> impl Future<Output = Result<Work, StoreError>> + Send;

    /// The person `issuer` vouched for as `subject` in `project`, made the first time as part of
    /// `work`.
    fn person(
        &self,
        work: &mut Work,
        project: &ProjectId,
        person: (&str, &str),
    ) -> impl Future<Output = Result<Person, StoreError>> + Send;

    /// Opens a session of `person` for `seconds`, keeping `tokens`; the random value of its cookie,
    /// made here.
    fn open_session(
        &self,
        project: &ProjectId,
        person: &PersonId,
        tokens: &Tokens,
        seconds: u32,
    ) -> impl Future<Output = Result<String, StoreError>> + Send;

    /// The session `cookie` holds, while it has not expired.
    fn session(
        &self,
        cookie: &Cookie,
    ) -> impl Future<Output = Result<Option<Session>, StoreError>> + Send;

    /// The session `id` of `project`, while it has not expired.
    fn session_by_id(
        &self,
        project: &ProjectId,
        id: &SessionId,
    ) -> impl Future<Output = Result<Option<Session>, StoreError>> + Send;

    /// Deletes the session `id`, so its cookie opens nothing.
    fn end_session(
        &self,
        project: &ProjectId,
        id: &SessionId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Keeps `act`, which `session`'s person asks for, with a ticket when its kind has one.
    fn create_act(
        &self,
        project: &ProjectId,
        session: &Session,
        act: &Act,
    ) -> impl Future<Output = Result<NewAct, StoreError>> + Send;

    /// Every approval of a version's changes performed in `project`, oldest first.
    fn approvals(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<ApprovalMade>, StoreError>> + Send;

    /// The act `act` of `session`, held until the claim ends; `None` for another session's.
    fn act(
        &self,
        project: &ProjectId,
        session: &SessionId,
        act: &ActId,
    ) -> impl Future<Output = Result<Option<(ActState, Self::Claim)>, StoreError>> + Send;
}

/// A trusted provider as `egress` answers it.
pub struct Discovered {
    pub authorization_endpoint: String,
    pub key_set: Map<String, Value>,
}

/// A code exchange `egress` makes with the project's client secret, which only it opens.
pub struct Exchange<'a> {
    pub project: &'a ProjectId,
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub code: &'a str,
    pub verifier: &'a str,
    pub redirect_uri: &'a str,
}

/// Why `egress` gave nothing usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EgressError {
    #[error("egress is not configured to reach that provider")]
    NotConfigured,
    #[error("the provider refused the code exchange")]
    Refused,
    #[error("egress or the provider could not be reached, or answered something else")]
    Unavailable,
}

/// `egress`, the only unit that reaches an OIDC provider.
pub trait Providers: Sync {
    /// The provider's authorization endpoint and key set; `kid`, the key id a token named, has a
    /// key set without it fetched again, as often as `egress` allows.
    fn discover(
        &self,
        issuer: &str,
        kid: Option<&str>,
    ) -> impl Future<Output = Result<Discovered, EgressError>> + Send;

    /// Exchanges an authorization code for the provider's tokens.
    fn exchange(
        &self,
        exchange: &Exchange<'_>,
    ) -> impl Future<Output = Result<Tokens, EgressError>> + Send;
}

/// An authorization request to build.
pub struct Request<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub authorization_endpoint: &'a str,
    pub redirect_uri: &'a str,
    /// Whether the person must authenticate again now, whatever session the provider holds.
    pub reauthenticate: bool,
}

/// Where to send the browser, and the random values the request carries, which the sign-in keeps.
pub struct Authorization {
    pub url: String,
    pub state: String,
    pub nonce: String,
    pub verifier: String,
}

/// What an ID token must be: from `issuer`, for `client_id`, carrying `nonce`, signed by a key of
/// `key_set`.
pub struct Expected<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub nonce: &'a str,
    pub key_set: &'a Map<String, Value>,
}

/// Whom a verified ID token names, and when they authenticated, in seconds since the Unix epoch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    pub subject: String,
    pub auth_time: Option<i64>,
}

/// Why an ID token or an authorization request was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Unverified {
    #[error("the token names a key the key set does not hold")]
    UnknownKey(String),
    #[error("the token or the request is not valid")]
    Refused,
}

/// The OIDC relying party: it writes no authentication logic of conductor's own.
pub trait RelyingParty: Sync {
    /// The authorization request: the code flow with PKCE, the `openid` scope only, a state and a
    /// nonce, and a fresh authentication when `reauthenticate`.
    ///
    /// # Errors
    ///
    /// When the provider's endpoint or the redirect URI is not a URL.
    fn authorization(&self, request: &Request<'_>) -> Result<Authorization, Unverified>;

    /// The ID token's subject and authentication time, once it is what `expected` says.
    ///
    /// # Errors
    ///
    /// When it is not, naming the key id it carries when the key set lacks it.
    fn verify(&self, id_token: &str, expected: &Expected<'_>) -> Result<Verified, Unverified>;
}

/// Why a project's provider is not one to sign in through.
#[derive(Debug, thiserror::Error)]
pub enum ClientRefusal {
    #[error("the project does not trust `{0}`")]
    Untrusted(String),
    #[error("no one signs in through `{0}`: its client secret is not stored")]
    NotStored(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// Tenancy: each project's providers, its invitations and its project admins.
pub trait Tenants: Sync {
    fn issuers(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<String>, StoreError>> + Send;

    /// The platform's client id at `project`'s provider `issuer`.
    fn client(
        &self,
        project: &ProjectId,
        issuer: &str,
    ) -> impl Future<Output = Result<String, ClientRefusal>> + Send;

    fn open_invitation(
        &self,
        project: &ProjectId,
        token: &str,
    ) -> impl Future<Output = Result<Option<InvitationId>, StoreError>> + Send;

    /// Names, as part of `work`, the person project admin with `invitation` of its project; `false`
    /// once someone redeemed it.
    fn redeem(
        &self,
        work: &mut Work,
        invitation: (&ProjectId, &InvitationId),
        person: (&str, &str),
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;

    fn is_admin(
        &self,
        project: &ProjectId,
        person: (&str, &str),
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

/// The record, which keeps every refused sign-in by issuer and subject.
pub trait Refusals: Sync {
    /// How many refused sign-ins of the person were recorded in the last `seconds`.
    fn recorded(
        &self,
        project: &ProjectId,
        person: (&str, &str),
        seconds: u32,
    ) -> impl Future<Output = Result<u32, StoreError>> + Send;

    fn record(
        &self,
        project: &ProjectId,
        person: (&str, &str),
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Records, as part of `work`, that `person` redeemed an invitation and became a project admin.
    fn redeemed(
        &self,
        work: &mut Work,
        project: &ProjectId,
        person: &PersonId,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;
}

/// Why an act's effect was not performed; the act stays unperformed.
#[derive(Debug, thiserror::Error)]
pub enum EffectRefusal {
    #[error(
        "the version is not the project's newest, or its manifest is not the one shown; ask again for the newest"
    )]
    Outdated,
    #[error("the connector has no live credential")]
    NoCredential,
    #[error("the sealed credential does not name this act's ticket")]
    OtherTicket,
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The modules that perform each act's effect, as `person` of `project`.
pub trait Effects: Sync {
    /// The project's public key for sealing, and its id.
    fn project_key(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<ProjectKey, VaultError>> + Send;

    /// Approves the changes of the version `act` names, only while it is the project's newest
    /// with that manifest.
    fn approve(
        &self,
        acting: (&ProjectId, &PersonId),
        version: (&VersionId, &str),
    ) -> impl Future<Output = Result<(), EffectRefusal>> + Send;

    /// Stores `sealed` in `vault` as `connector`'s credential, and records it live.
    fn enter(
        &self,
        acting: (&ProjectId, &PersonId),
        connector: &str,
        sealed: &Sealed,
    ) -> impl Future<Output = Result<(), EffectRefusal>> + Send;

    /// Revokes `connector`'s live credential; the revocation.
    fn revoke(
        &self,
        acting: (&ProjectId, &PersonId),
        connector: &str,
    ) -> impl Future<Output = Result<RevocationId, EffectRefusal>> + Send;
}
