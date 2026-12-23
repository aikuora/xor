//! What a governance client's sign-in and its governance tokens need from outside: where each
//! one-time code and each governance token's row are kept.

use std::future::Future;

use crate::database::StoreError;
use crate::ids::{ActId, GovernanceTokenId, PersonId, ProjectId};

use super::Person;

/// What a governance client's sign-in is bound to: the client, the redirect address it named, its
/// `state` and its PKCE challenge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Binding {
    pub client_id: String,
    pub redirect_uri: String,
    pub state: String,
    pub challenge: String,
}

/// A one-time code to keep for a client's sign-in: the sign-in's row, the person admitted, when
/// they authenticated as the provider said, and the code itself, which only its hash is kept of.
// It never derives `Debug`, so the code cannot be printed.
pub struct NewCode<'a> {
    pub sign_in: &'a str,
    pub person: &'a PersonId,
    pub auth_time: Option<i64>,
    pub code: &'a str,
}

/// A one-time code as it is spent: the code, its client, and the challenge of the verifier that
/// came with it; for a sign-in's code, also the redirect address it was sent to.
// It never derives `Debug`, so the code cannot be printed.
pub struct Spend<'a> {
    pub code: &'a str,
    pub client_id: &'a str,
    pub redirect_uri: Option<&'a str>,
    pub challenge: &'a str,
}

/// Whom a sign-in's code was sent for, and when they authenticated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spent {
    pub person: Person,
    pub auth_time: i64,
}

/// A governance token's row about to be kept: its person, its client, when they authenticated, and
/// how many seconds it lasts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewToken<'a> {
    pub person: &'a PersonId,
    pub client_id: &'a str,
    pub auth_time: i64,
    pub seconds: u32,
}

/// A governance token's row as kept: its id, and when it was issued and expires, in whole seconds
/// by the database's clock.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptToken {
    pub id: GovernanceTokenId,
    pub issued: i64,
    pub expires: i64,
}

/// A governance token that still counts: its person, and when it expires, in RFC 3339 in UTC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counting {
    pub person: Person,
    pub expires_at: String,
}

/// An act asked with a governance token and not yet performed: its person, and the client whose
/// token asked it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AskedAct {
    pub person: Person,
    pub client_id: String,
}

/// Where one-time codes and governance tokens' rows are kept.
pub trait GovernanceStore: Sync {
    /// Keeps `code` for the sign-in it names, which its client trades within `CODE_SECONDS`.
    fn issue_code(
        &self,
        project: &ProjectId,
        code: NewCode<'_>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// Spends a sign-in's code, never an act's: unexpired, unspent, for its client and redirect
    /// address, with the verifier its challenge names; whom it was sent for.
    fn spend_code(
        &self,
        project: &ProjectId,
        spend: &Spend<'_>,
    ) -> impl Future<Output = Result<Option<Spent>, StoreError>> + Send;

    /// Keeps a governance token's row, first deleting the project's rows that expired over a day
    /// ago.
    fn issue_token(
        &self,
        project: &ProjectId,
        token: &NewToken<'_>,
    ) -> impl Future<Output = Result<KeptToken, StoreError>> + Send;

    /// The governance token `id` of `person` through `client_id`, while it has neither expired by
    /// the database's clock nor ended.
    fn counting(
        &self,
        project: &ProjectId,
        token: (&GovernanceTokenId, &PersonId, &str),
    ) -> impl Future<Output = Result<Option<Counting>, StoreError>> + Send;

    /// Ends the governance token `only`, or every governance token of `person` when it is `None`.
    fn end_tokens(
        &self,
        project: &ProjectId,
        person: &PersonId,
        only: Option<&GovernanceTokenId>,
    ) -> impl Future<Output = Result<(), StoreError>> + Send;

    /// The act `act`, when a governance token asked it and it is not performed.
    fn asked_act(
        &self,
        project: &ProjectId,
        act: &ActId,
    ) -> impl Future<Output = Result<Option<AskedAct>, StoreError>> + Send;
}
