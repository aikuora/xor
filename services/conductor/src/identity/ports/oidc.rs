//! What a sign-in needs to reach an OIDC provider: `egress`, which reaches each one, and the OIDC
//! relying party, which builds the authorization request and verifies ID tokens.

use std::future::Future;

use serde_json::{Map, Value};

use crate::ids::ProjectId;

use super::Tokens;

/// A trusted provider as `egress` answers it.
pub struct Discovered {
    /// None for a provider `egress` believes only for its key set, which no one signs in through.
    pub authorization_endpoint: Option<String>,
    /// The token endpoint, as the provider's discovery document names it; none with the
    /// authorization endpoint.
    pub token_endpoint: Option<String>,
    pub key_set: Map<String, Value>,
}

/// A code exchange `egress` makes with the project's client secret, which only it opens, or, at the
/// team issuer, with a client assertion signed with the engine's own key.
pub struct Exchange<'a> {
    pub project: &'a ProjectId,
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub code: &'a str,
    pub verifier: &'a str,
    pub redirect_uri: &'a str,
    /// The token endpoint a client assertion is signed for, as its audience, in place of the
    /// project's client secret; `None` exchanges with the secret.
    pub assertion_audience: Option<&'a str>,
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
#[derive(Clone, Copy)]
pub struct Expected<'a> {
    pub issuer: &'a str,
    pub client_id: &'a str,
    pub nonce: &'a str,
    pub key_set: &'a Map<String, Value>,
}

/// Whom a verified ID token names, when they authenticated, in seconds since the Unix epoch, and
/// the team issuer's role claim, `xor_project_admin`, as the token carries it, read only at the
/// team issuer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verified {
    pub subject: String,
    pub auth_time: Option<i64>,
    pub project_admin: Option<Value>,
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
