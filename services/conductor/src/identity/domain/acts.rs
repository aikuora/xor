//! An admin act: what a project admin asks to do, created first, then performed once by the session
//! that asked for it, only after a sign-in made for it.

/// How long after a reauthentication an act may be performed, in seconds.
pub const REAUTHENTICATED_SECONDS: i64 = 300;

/// What an admin asks to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActKind {
    /// Approving what a deployed version waits on.
    ApproveChanges,
    /// Entering a connector's credential, sealed in the browser for the act's ticket.
    EnterCredential,
    /// Revoking a connector's credential.
    RevokeCredential,
}

impl ActKind {
    pub const ALL: [Self; 3] = [
        Self::ApproveChanges,
        Self::EnterCredential,
        Self::RevokeCredential,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ApproveChanges => "approve_changes",
            Self::EnterCredential => "enter_credential",
            Self::RevokeCredential => "revoke_credential",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == text)
    }

    /// Whether the act carries a ticket, which sealed bytes name so they are entered only by it.
    pub fn has_ticket(self) -> bool {
        self == Self::EnterCredential
    }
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
}

/// An act as its session finds it. Times are seconds since the Unix epoch, as an ID token's
/// `auth_time` counts them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActState {
    pub kind: ActKind,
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
    /// so a provider that reused an earlier sign-in is refused.
    pub fn accepts(&self, auth_time: i64) -> Result<(), ActRefusal> {
        if self.performed {
            return Err(ActRefusal::Performed);
        }
        if auth_time < self.created {
            return Err(ActRefusal::NotReauthenticated);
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
