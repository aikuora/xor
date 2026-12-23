//! An admin act: what a project admin asks to do and what about, created first, then performed
//! once by the session that asked for it, only after a sign-in made for it.

use protocol::ProviderKind;

use crate::ids::VersionId;

/// How long after a reauthentication an act may be performed, in seconds.
pub const REAUTHENTICATED_SECONDS: i64 = 300;
/// How far ahead of conductor's clock a provider's may run, in seconds. An `auth_time` further
/// ahead is refused: counted from a moment still to come, it would stretch the time an act may be
/// performed in past `REAUTHENTICATED_SECONDS`.
pub const CLOCK_SKEW_SECONDS: i64 = 60;

/// What an admin asks to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActKind {
    /// Approving what a deployed version waits on.
    ApproveChanges,
    /// Entering a connector's credential or a model provider's key, sealed in the browser for the
    /// act's ticket.
    EnterCredential,
    /// Revoking a connector's credential or a model provider's key.
    RevokeCredential,
    /// Adding an app of a trusted provider, which is given its secret.
    AddApp,
    /// Removing an app, which stops every token traded through it.
    RemoveApp,
    /// Turning the project's review setting on or off.
    SetReview,
}

impl ActKind {
    pub const ALL: [Self; 6] = [
        Self::ApproveChanges,
        Self::EnterCredential,
        Self::RevokeCredential,
        Self::AddApp,
        Self::RemoveApp,
        Self::SetReview,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApproveChanges => "approve_changes",
            Self::EnterCredential => "enter_credential",
            Self::RevokeCredential => "revoke_credential",
            Self::AddApp => "add_app",
            Self::RemoveApp => "remove_app",
            Self::SetReview => "set_review",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    /// Whether the act carries a ticket, which sealed bytes name so they are entered only by it.
    pub fn has_ticket(self) -> bool {
        self == Self::EnterCredential
    }

    /// The act about `target`, only when its kind is about that kind of thing: approving names a
    /// version and its manifest's hash, entering and revoking a credential name its connector or
    /// its model provider, adding and removing an app name its issuer and client id, and setting
    /// the review names the value it sets.
    pub fn about(self, target: Target) -> Option<Act> {
        let fits = matches!(
            (&target, self),
            (Target::Version { .. }, Self::ApproveChanges)
                | (
                    Target::Connector(_) | Target::ModelProvider { .. },
                    Self::EnterCredential | Self::RevokeCredential
                )
                | (Target::App { .. }, Self::AddApp | Self::RemoveApp)
                | (Target::Review { .. }, Self::SetReview)
        );
        fits.then_some(Act { kind: self, target })
    }
}

/// What an act is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A version, by its id and its manifest's `sha256` in lowercase hexadecimal, as the project
    /// admin saw it.
    Version { version: VersionId, hash: String },
    /// A connector, by its name.
    Connector(String),
    /// A declared model provider, by its name and the kind the act names for it.
    ModelProvider { name: String, kind: ProviderKind },
    /// An app of a trusted provider, by its issuer and its client id there, both as a trusted
    /// provider's are written.
    App { issuer: String, client_id: String },
    /// The project's review setting, by whether it is to require a review.
    Review { required: bool },
}

impl Target {
    /// A version's target, only with a hash of 64 lowercase hexadecimal digits.
    pub fn version(version: VersionId, hash: &str) -> Option<Self> {
        let hex = hash.len() == 64
            && hash
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
        hex.then(|| Self::Version {
            version,
            hash: hash.to_owned(),
        })
    }

    /// A connector's target, only with a name of the project format.
    pub fn connector(name: &str) -> Option<Self> {
        is_name(name).then(|| Self::Connector(name.to_owned()))
    }

    /// A model provider's target, only with a name of the project format.
    pub fn model_provider(name: &str, kind: ProviderKind) -> Option<Self> {
        is_name(name).then(|| Self::ModelProvider {
            name: name.to_owned(),
            kind,
        })
    }
}

/// Whether `name` is a name of the project format: a lowercase letter, then up to 63 lowercase
/// letters, digits or underscores.
fn is_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    let first = bytes.next().is_some_and(|byte| byte.is_ascii_lowercase());
    let rest = bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    first && rest && name.len() <= 64
}

/// An act of a kind, about its target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Act {
    pub kind: ActKind,
    pub target: Target,
}

/// Why an act is not performed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ActRefusal {
    #[error("the act was already performed")]
    Performed,
    #[error("the act needs a sign-in made for it after it was asked for")]
    NotReauthenticated,
    #[error("the sign-in made for the act is over 5 minutes old; sign in again for it")]
    Stale,
    #[error("the provider says the person authenticated later than now; its clock runs ahead")]
    Ahead,
}

/// An act as its session finds it. Times are seconds since the Unix epoch, as an ID token's
/// `auth_time` counts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActState {
    pub act: Act,
    /// The ticket sealed bytes must name, for entering a credential.
    pub ticket: Option<String>,
    /// When it was asked for, to the second below.
    pub created: i64,
    /// When the person authenticated in the sign-in made for it, as the provider said.
    pub auth_time: Option<i64>,
    pub performed: bool,
    /// The moment it is asked about.
    pub now: i64,
}

impl ActState {
    /// A sign-in made for the act counts only if the person authenticated after it was asked for,
    /// so a provider that reused an earlier sign-in is refused, and not later than now, give or
    /// take the clocks' skew.
    pub fn accepts(&self, auth_time: i64) -> Result<(), ActRefusal> {
        if self.performed {
            return Err(ActRefusal::Performed);
        }
        if auth_time < self.created {
            return Err(ActRefusal::NotReauthenticated);
        }
        if auth_time > self.now.saturating_add(CLOCK_SKEW_SECONDS) {
            return Err(ActRefusal::Ahead);
        }
        Ok(())
    }

    /// An act is performed once, within 5 minutes of a sign-in made for it after it was asked for.
    pub fn performable(&self) -> Result<(), ActRefusal> {
        let auth_time = self.auth_time.ok_or(ActRefusal::NotReauthenticated)?;
        self.accepts(auth_time)?;
        if self.now - auth_time > REAUTHENTICATED_SECONDS {
            return Err(ActRefusal::Stale);
        }
        Ok(())
    }
}
