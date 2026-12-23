//! What identity needs from outside: where people, sign-ins, sessions and acts are kept; `egress`,
//! which reaches each OIDC provider; the OIDC relying party, which builds the authorization request
//! and verifies ID tokens; tenancy, which knows each project's providers and project admins; the
//! record, which keeps every refused sign-in and redemption; the modules each act's effect is
//! performed by; in `tokens`, what the token exchange and every end user's route need; and, in
//! `clients`, where a governance client's codes and tokens are kept.

use std::future::Future;

use serde_json::{Map, Value};

use crate::database::{StoreError, Work};
use crate::ids::{
    ActId, GovernanceTokenId, InvitationId, PersonId, ProjectId, SessionId, VersionId,
};

use super::domain::{Act, ActState, Cookie, Purpose};

mod clients;
mod effects;
mod tokens;

pub use clients::{
    AskedAct, Binding, Counting, GovernanceStore, KeptToken, NewCode, NewToken, Spend, Spent,
};
pub use effects::{EffectRefusal, Effects};
pub use tokens::{
    AppFound, Apps, EndUserRow, EndUserStore, IdTokens, PersonTokens, Signer, Stamp, Unsigned,
};

/// A sign-in about to start: the provider, what the authorization request made, its purpose, and
/// the governance client it ends at, when one asked for it.
pub struct NewSignIn<'a> {
    pub issuer: &'a str,
    pub state: &'a str,
    pub nonce: &'a str,
    pub verifier: &'a str,
    pub purpose: &'a Purpose,
    pub client: Option<&'a Binding>,
}

/// A sign-in whose callback came back to the browser that started it, now used: its row, and what
/// it was started with.
pub struct SignIn {
    pub id: String,
    pub issuer: String,
    pub nonce: String,
    pub verifier: String,
    pub purpose: Purpose,
    pub client: Option<Binding>,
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

/// Who asks an act: a console session, or a governance token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Asker<'a> {
    Session(&'a SessionId),
    Token(&'a GovernanceTokenId),
}

/// Whose act is looked up: one a console session asked, or one a governance token of this person
/// asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActOf<'a> {
    Session(&'a SessionId),
    Person(&'a PersonId),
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

    /// Spends the code of a sign-in made for this act, unexpired and unspent, for the client and
    /// with the verifier `spend` names; whether there was one.
    fn spend_code(
        &mut self,
        spend: &Spend<'_>,
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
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

    /// Keeps `act`, which `person` asks for as `asker`, with a ticket when its kind has one.
    fn create_act(
        &self,
        project: &ProjectId,
        asker: (Asker<'_>, &PersonId),
        act: &Act,
    ) -> impl Future<Output = Result<NewAct, StoreError>> + Send;

    /// Every approval of a version's changes performed in `project`, oldest first.
    fn approvals(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Vec<ApprovalMade>, StoreError>> + Send;

    /// The act `act` of `of`, held until the claim ends; `None` for anyone else's.
    fn act(
        &self,
        project: &ProjectId,
        of: ActOf<'_>,
        act: &ActId,
    ) -> impl Future<Output = Result<Option<(ActState, Self::Claim)>, StoreError>> + Send;
}

/// A trusted provider as `egress` answers it.
pub struct Discovered {
    /// None for a provider `egress` believes only for its key set, which no one signs in through.
    pub authorization_endpoint: Option<String>,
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
    /// The provider's key set, and its authorization endpoint when one may sign in through it;
    /// `kid`, the key id a token named, has a key set without it fetched again, as often as
    /// `egress` allows.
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
    /// Whom the provider should sign in, as a governance client named them (`OpenID` Connect
    /// Core, section 3.1.2.1).
    pub login_hint: Option<&'a str>,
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

    /// A one-time code for a governance client: 32 random bytes, in unpadded base64url.
    fn code(&self) -> String;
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
