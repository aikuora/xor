//! A trusted identity provider: its issuer and the platform's client id there, and the life of its
//! client secret, which is sealed for the project's key, stored once and never replaced, so an
//! operator cannot lock the project's admins out after it was made.

use protocol::{CLIENT_ID_MAX_CHARS, ISSUER_MAX_CHARS};

/// An OIDC provider a project trusts, with the platform's client id there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub issuer: String,
    pub client_id: String,
}

/// Which issuers a project may trust when it is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Issuers {
    /// Only `https://` issuers.
    Https,
    /// `https://` issuers and `http://localhost` ones, which only the operator of a platform on one
    /// machine allows, as only there may a provider live at a private address.
    Local,
}

impl Provider {
    /// Checks an issuer `allowed` lets a project trust and a client id of printable characters
    /// without whitespace.
    pub fn parse(issuer: &str, client_id: &str, allowed: Issuers) -> Result<Self, String> {
        let shown: String = issuer.chars().take(80).collect();
        if !is_issuer(issuer) {
            return Err(format!("`{shown}` is not an https:// issuer"));
        }
        if is_local(issuer) && allowed == Issuers::Https {
            return Err(format!(
                "`{shown}` is a local issuer, which only a platform on one machine allows"
            ));
        }
        if !is_client_id(client_id) {
            return Err(format!(
                "a client id has 1 to {CLIENT_ID_MAX_CHARS} printable characters without whitespace"
            ));
        }
        Ok(Self {
            issuer: issuer.to_owned(),
            client_id: client_id.to_owned(),
        })
    }
}

/// Whether `text` holds no whitespace and no control character.
fn plain(text: &str) -> bool {
    !text
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
}

/// An OIDC issuer: an `https://` URL with a host, or an `http://localhost` one, without spaces, as
/// long as `vault` and `egress` accept one. Whether a project may trust a local one is decided
/// only when it is made.
pub fn is_issuer(issuer: &str) -> bool {
    let https = issuer
        .strip_prefix("https://")
        .is_some_and(|rest| rest.split('/').next().is_some_and(|host| !host.is_empty()));
    issuer.chars().count() <= ISSUER_MAX_CHARS && plain(issuer) && (https || is_local(issuer))
}

/// `http://localhost`, with or without a port, then a path or nothing.
fn is_local(issuer: &str) -> bool {
    let Some(rest) = issuer.strip_prefix("http://localhost") else {
        return false;
    };
    let port = rest.split('/').next().unwrap_or_default();
    port.is_empty()
        || port
            .strip_prefix(':')
            .and_then(|digits| digits.parse::<u16>().ok())
            .is_some_and(|number| number > 0)
}

/// A client id: 1 to 255 printable characters without whitespace.
pub fn is_client_id(client_id: &str) -> bool {
    !client_id.is_empty() && client_id.chars().count() <= CLIENT_ID_MAX_CHARS && plain(client_id)
}

/// Why a provider's client secret may not be sealed or stored now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretRefusal {
    /// Its secret is stored, and is never replaced.
    Stored,
    /// The ticket is not the one issued for it, or it was already accepted.
    OtherTicket,
}

/// Where a provider's client secret stands: the ticket issued to seal it, if one waits, and
/// whether `vault` stores it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretState {
    pub ticket: Option<String>,
    pub stored: bool,
}

impl SecretState {
    /// A ticket to seal the secret is issued only while none is stored.
    pub fn sealable(&self) -> Result<(), SecretRefusal> {
        if self.stored {
            Err(SecretRefusal::Stored)
        } else {
            Ok(())
        }
    }

    /// A sealed secret is accepted only while none is stored, and only with the ticket issued for
    /// it, in any case, since tickets are UUIDs.
    pub fn accepts(&self, ticket: &str) -> Result<(), SecretRefusal> {
        self.sealable()?;
        match &self.ticket {
            Some(issued) if issued.eq_ignore_ascii_case(ticket) => Ok(()),
            _ => Err(SecretRefusal::OtherTicket),
        }
    }
}

/// What signing in through a provider needs from tenancy: the platform's client id there, and
/// whether its client secret is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderClient {
    /// `None` for a provider trusted before client ids were kept.
    pub client_id: Option<String>,
    pub secret_stored: bool,
}

impl ProviderClient {
    /// The client id a sign-in uses; `None` while the secret is not stored, since the code
    /// exchange could not succeed.
    pub fn for_sign_in(&self) -> Option<&str> {
        self.client_id.as_deref().filter(|_| self.secret_stored)
    }
}
