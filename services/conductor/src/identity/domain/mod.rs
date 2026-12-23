//! Identity's rules, without I/O: what a browser's cookie holds, what a sign-in is for, how long a
//! sign-in and a session last, how many refused sign-ins a person may leave in the record, when
//! an admin act may be performed and what it is about, what the token exchange trades and issues,
//! the governance clients the installer registered, what a client's sign-in carries and trades,
//! and which projects the team issuer's role claim names.

mod acts;
mod clients;
mod codes;
mod team;
mod tokens;

pub use acts::{Act, ActKind, ActRefusal, ActState, Target};
pub use clients::{Client, Clients, Redirect, Requested};
pub use codes::{
    CODE_SECONDS, challenge_of, code_grant, governance_audience, is_challenge, is_state,
};
pub use team::claims_project;
pub use tokens::{
    ACCESS_TOKEN_TYPE, AppCredentials, GRANT_TYPE, ID_TOKEN_TYPE, OAuthError, PLATFORM_TOKEN_TYPE,
    PlatformClaims, ProviderClaims, Standing, TokenLifetime, after_sign_out, audience, expiry,
    first_second, revoked_token, subject_token,
};

use crate::ids::{ActId, InvitationId, ProjectId, SessionId};

/// How long a sign-in under way waits for the provider's callback, in seconds.
pub const SIGN_IN_SECONDS: u32 = 600;
/// The longest a console session lasts, and how long it lasts unless the operator shortens it.
pub const SESSION_MAX_SECONDS: u32 = 12 * 3600;
/// How many refused sign-ins of one person, by issuer and subject, are recorded per period; any
/// more within it are refused without an entry, so no one floods the record.
pub const REFUSALS_MAX: u32 = 5;
/// The period over which refused sign-ins are counted, in seconds.
pub const REFUSAL_PERIOD_SECONDS: u32 = 3600;
/// Where the provider sends the browser back, below the platform's address: one path for every
/// project, since a client registers its redirect URIs at the provider.
pub const CALLBACK_PATH: &str = "/v1/sign-in/callback";

/// How long a console session lasts: positive, and at most `SESSION_MAX_SECONDS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lifetime(u32);

impl Lifetime {
    /// `seconds`, when it is a lifetime a session may have.
    pub fn new(seconds: u32) -> Option<Self> {
        (1..=SESSION_MAX_SECONDS)
            .contains(&seconds)
            .then_some(Self(seconds))
    }

    pub fn seconds(self) -> u32 {
        self.0
    }
}

impl Default for Lifetime {
    fn default() -> Self {
        Self(SESSION_MAX_SECONDS)
    }
}

/// The platform's address as a browser reaches it: the origin every console request must come
/// from, and the base of the callback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    origin: String,
}

impl Address {
    /// `origin`, as a browser writes it in an `Origin` header: a scheme, a host and a port that is
    /// not the scheme's default, with nothing after it.
    pub fn new(origin: String) -> Self {
        Self { origin }
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    /// The redirect URI every sign-in names.
    pub fn callback(&self) -> String {
        format!("{}{CALLBACK_PATH}", self.origin)
    }
}

/// What a browser's sign-in or session cookie holds: its project, then a random value whose hash
/// the row keeps, so the row is found inside its project and nowhere else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cookie {
    pub project: ProjectId,
    pub secret: String,
}

impl Cookie {
    /// `<project id>.<random value>`, both UUIDs; anything else is no cookie of conductor's.
    pub fn parse(text: &str) -> Option<Self> {
        let (project, secret) = text.split_once('.')?;
        let project = ProjectId::parse(project).ok()?;
        protocol::is_uuid(secret).then(|| Self {
            project,
            secret: secret.to_ascii_lowercase(),
        })
    }

    /// The value a browser keeps.
    pub fn value(&self) -> String {
        format!("{}.{}", self.project, self.secret)
    }
}

/// What a sign-in is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// Redeeming the invitation of a project admin of the project.
    Redeem(InvitationId),
    /// Opening a session for someone who already is a project admin.
    SignIn,
    /// Signing a session's person in again for one act of that session.
    Reauthenticate { session: SessionId, act: ActId },
    /// Signing the person who asked an act with a governance token in again for it, through the
    /// client that asked.
    Act(ActId),
}

impl Purpose {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Redeem(_) => "redeem",
            Self::SignIn => "sign_in",
            Self::Reauthenticate { .. } | Self::Act(_) => "reauthenticate",
        }
    }

    /// Whether the person must authenticate again now, whatever session the provider holds.
    pub fn reauthenticates(&self) -> bool {
        matches!(self, Self::Reauthenticate { .. } | Self::Act(_))
    }
}

/// Whether a person refused `recorded` times in the current period may be refused with one more
/// entry in the record.
pub fn refusal_recorded(recorded: u32) -> bool {
    recorded < REFUSALS_MAX
}

#[cfg(test)]
mod tests;
