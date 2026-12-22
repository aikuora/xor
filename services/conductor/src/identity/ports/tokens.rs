//! What the token exchange and every end user's route need from outside: the keys platform tokens
//! are signed and checked with, wherever they are kept; the check of a provider's ID token; the
//! people a project keeps, with when each last signed out; and tenancy's apps.

use std::future::Future;

use serde_json::{Map, Value};

use crate::database::{StoreError, Work};
use crate::ids::{PersonId, ProjectId};

use super::super::domain::{PlatformClaims, ProviderClaims};

/// A platform token could not be signed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the platform token could not be signed")]
pub struct Unsigned;

/// The keys of platform tokens: one signs, and each kept one checks and is published.
pub trait Signer: Send + Sync {
    /// `claims` signed with `EdDSA` by the key that signs, as a platform token.
    ///
    /// # Errors
    ///
    /// When the key cannot sign.
    fn sign(&self, claims: &PlatformClaims) -> Result<String, Unsigned>;

    /// The claims of `token`, once it is a platform token signed by a key kept, from `issuer` for
    /// `audience`; whether it expired is for the database's clock to say.
    fn check(&self, token: &str, expected: (&str, &str)) -> Option<PlatformClaims>;

    /// The public half of each key kept, as a JWK Set.
    fn published(&self) -> Value;
}

/// The check of a provider's ID token, which writes no token logic of conductor's own.
pub trait IdTokens: Sync {
    /// The key id an RS256 token's header names; `None` for any other algorithm or no key id.
    fn key_id(&self, token: &str) -> Option<String>;

    /// The claims of `token`, once its RS256 signature checks with the key its key id names in
    /// `key_set`, its `iss` is `issuer` and its `aud` holds `client_id`, as `expected` names them.
    fn verify(
        &self,
        token: &str,
        key_set: &Map<String, Value>,
        expected: (&str, &str),
    ) -> Option<ProviderClaims>;
}

/// A person as the exchange finds or adds them: their id, and the whole second they last signed
/// out in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndUserRow {
    pub id: PersonId,
    pub signed_out: Option<i64>,
}

/// What a platform token's person is now: their issuer, the whole second they last signed out in,
/// and the database's clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonTokens {
    pub issuer: String,
    pub signed_out: Option<i64>,
    pub now: i64,
}

/// When a platform token is issued, by the database's clock, and its random id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub issued: i64,
    pub id: String,
}

/// The people a project keeps, with when each last signed out.
pub trait EndUserStore: Sync {
    /// A work of `project`, which an exchange or a revocation runs in.
    fn begin(&self, project: &ProjectId) -> impl Future<Output = Result<Work, StoreError>> + Send;

    /// The database's clock, in whole seconds.
    fn now(&self, work: &mut Work) -> impl Future<Output = Result<i64, StoreError>> + Send;

    /// The person `issuer` vouched for as `subject` in `project`, added the first time as part of
    /// `work`, which holds their row until it ends, so a sign-out waits for it.
    fn end_user(
        &self,
        work: &mut Work,
        project: &ProjectId,
        person: (&str, &str),
    ) -> impl Future<Output = Result<EndUserRow, StoreError>> + Send;

    /// The time a platform token is issued at: `first`, the first second it would count, waited
    /// for when that is the next one, else the database's clock now.
    fn stamp(
        &self,
        work: &mut Work,
        first: i64,
    ) -> impl Future<Output = Result<Stamp, StoreError>> + Send;

    /// What `person` of `project` is now, as part of `work`, which holds their row until it ends,
    /// so a sign-out waits for it; `None` for no such person.
    fn tokens_of(
        &self,
        work: &mut Work,
        person: &PersonId,
    ) -> impl Future<Output = Result<Option<PersonTokens>, StoreError>> + Send;

    /// Stops every token of `person`, whom `issuer` vouched for, issued until now; `false` for no
    /// such person.
    fn sign_out(
        &self,
        work: &mut Work,
        person: (&PersonId, &str),
    ) -> impl Future<Output = Result<bool, StoreError>> + Send;
}

/// The app an exchange or a revocation authenticated: its issuer, and the first whole second from
/// when it was added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppFound {
    pub issuer: String,
    pub added: i64,
}

/// Tenancy's apps, each held by the work that reads it until it ends.
pub trait Apps: Sync {
    /// Holds the app `client_id` of `project`, at any of its issuers, as part of `work`, shared,
    /// until it ends, as reading it does.
    fn hold(
        &self,
        work: &mut Work,
        project: &ProjectId,
        client_id: &str,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The app whose client id and secret were presented, `(client_id, secret)`.
    fn authenticated(
        &self,
        work: &mut Work,
        project: &ProjectId,
        presented: (&str, &str),
    ) -> impl Future<Output = Result<Option<AppFound>, StoreError>> + Send;

    /// The first whole second from when `app`, `(issuer, client_id)`, was added; `None` once it is
    /// removed.
    fn added(
        &self,
        work: &mut Work,
        project: &ProjectId,
        app: (&str, &str),
    ) -> impl Future<Output = Result<Option<i64>, StoreError>> + Send;
}
