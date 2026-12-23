//! The token exchange's rules, without I/O: the form it takes (RFC 8693) and the app's HTTP Basic
//! (RFC 6749, section 2.3.1), what a provider's ID token must hold to be traded, how long the
//! platform token it is traded for lasts, and whether a platform token still counts. Every time is
//! in whole seconds since the Unix epoch, by the database's clock.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

/// The one grant the exchange takes.
pub const GRANT_TYPE: &str = "urn:ietf:params:oauth:grant-type:token-exchange";
/// The one kind of subject token it trades: a provider's ID token.
pub const ID_TOKEN_TYPE: &str = "urn:ietf:params:oauth:token-type:id_token";
/// The one kind of token it issues: a platform token.
pub const ACCESS_TOKEN_TYPE: &str = "urn:ietf:params:oauth:token-type:access_token";
/// The `typ` of a platform token's header (RFC 9068), so no other JWT passes as one.
pub const PLATFORM_TOKEN_TYPE: &str = "at+jwt";
/// How far a provider's clock may be from the database's.
pub const LEEWAY_SECONDS: i64 = 60;
/// The longest a platform token lasts, and how long it lasts unless the operator shortens it.
pub const TOKEN_MAX_SECONDS: u32 = 3600;
pub const TOKEN_DEFAULT_SECONDS: u32 = 900;
/// The longest subject a person is kept by, as OIDC bounds it.
pub const SUBJECT_MAX_CHARS: usize = 255;

/// An exchange's refusal, in RFC 6749's words (section 5.2), which never say why a token was
/// refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthError {
    InvalidRequest,
    UnsupportedGrantType,
    InvalidGrant,
    InvalidClient,
}

impl OAuthError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidRequest => "invalid_request",
            Self::UnsupportedGrantType => "unsupported_grant_type",
            Self::InvalidGrant => "invalid_grant",
            Self::InvalidClient => "invalid_client",
        }
    }
}

/// How long a platform token lasts: positive, and at most `TOKEN_MAX_SECONDS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TokenLifetime(u32);

impl TokenLifetime {
    pub fn new(seconds: u32) -> Option<Self> {
        (1..=TOKEN_MAX_SECONDS)
            .contains(&seconds)
            .then_some(Self(seconds))
    }

    pub fn seconds(self) -> u32 {
        self.0
    }
}

impl Default for TokenLifetime {
    fn default() -> Self {
        Self(TOKEN_DEFAULT_SECONDS)
    }
}

/// The value of the one field `name` of `fields`; an error when it is there twice.
pub(super) fn field<'a>(
    fields: &'a [(String, String)],
    name: &str,
) -> Result<Option<&'a str>, OAuthError> {
    let mut found = fields.iter().filter(|(key, _)| key == name);
    let first = found.next().map(|(_, value)| value.as_str());
    match found.next() {
        Some(_) => Err(OAuthError::InvalidRequest),
        None => Ok(first),
    }
}

/// Refuses a form holding any field but `names`.
pub(super) fn only(fields: &[(String, String)], names: &[&str]) -> Result<(), OAuthError> {
    if fields
        .iter()
        .any(|(name, _)| !names.contains(&name.as_str()))
    {
        Err(OAuthError::InvalidRequest)
    } else {
        Ok(())
    }
}

/// Refuses a form that names no grant, or another than the token exchange.
fn granted(fields: &[(String, String)]) -> Result<(), OAuthError> {
    match field(fields, "grant_type")? {
        None => Err(OAuthError::InvalidRequest),
        Some(GRANT_TYPE) => Ok(()),
        Some(_) => Err(OAuthError::UnsupportedGrantType),
    }
}

/// Whether the form names its subject token as an ID token, and asks for an access token or for
/// no kind.
fn typed(fields: &[(String, String)]) -> Result<bool, OAuthError> {
    let subject = field(fields, "subject_token_type")? == Some(ID_TOKEN_TYPE);
    let asked = field(fields, "requested_token_type")?;
    Ok(subject && asked.is_none_or(|asked| asked == ACCESS_TOKEN_TYPE))
}

/// The provider's ID token an exchange form trades, once the form is RFC 8693's with nothing else:
/// the grant, the subject token as an ID token, and an access token as the one kind asked for.
pub fn subject_token(fields: &[(String, String)]) -> Result<&str, OAuthError> {
    granted(fields)?;
    only(
        fields,
        &[
            "grant_type",
            "subject_token",
            "subject_token_type",
            "requested_token_type",
        ],
    )?;
    let typed = typed(fields)?;
    match field(fields, "subject_token")? {
        Some(token) if typed && !token.is_empty() => Ok(token),
        _ => Err(OAuthError::InvalidRequest),
    }
}

/// The platform token a revocation form names (RFC 7009), with at most a hint of its kind.
pub fn revoked_token(fields: &[(String, String)]) -> Result<&str, OAuthError> {
    only(fields, &["token", "token_type_hint"])?;
    field(fields, "token_type_hint")?;
    match field(fields, "token")? {
        Some(token) if !token.is_empty() => Ok(token),
        _ => Err(OAuthError::InvalidRequest),
    }
}

/// An app's client id and secret, as its HTTP Basic carries them.
// It never derives `Debug`, so its secret cannot be printed.
pub struct AppCredentials {
    pub client_id: String,
    pub secret: String,
}

impl AppCredentials {
    /// What `Authorization: Basic` holds: the client id and the secret, each form-encoded, joined
    /// by `:` and written in base64 (RFC 6749, section 2.3.1); `None` for anything else.
    pub fn from_basic(header: &str) -> Option<Self> {
        let (scheme, encoded) = header.split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("basic") {
            return None;
        }
        let decoded = STANDARD.decode(encoded.trim()).ok()?;
        let pair = String::from_utf8(decoded).ok()?;
        let (client_id, secret) = pair.split_once(':')?;
        let (client_id, secret) = (form_decoded(client_id)?, form_decoded(secret)?);
        (!client_id.is_empty() && !secret.is_empty()).then_some(Self { client_id, secret })
    }
}

/// `text` decoded as `application/x-www-form-urlencoded` writes it: `+` for a space and `%XX` for
/// any other byte; `None` when an escape is not one or the bytes are not UTF-8.
fn form_decoded(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(match byte {
            b'+' => b' ',
            b'%' => {
                let high = char::from(rest.next()?).to_digit(16)?;
                let low = char::from(rest.next()?).to_digit(16)?;
                u8::try_from(high * 16 + low).ok()?
            }
            other => other,
        });
    }
    String::from_utf8(bytes).ok()
}

/// What the exchange reads of a provider's ID token once its signature, issuer and audience
/// checked, and nothing more: a claim of another type never refuses a token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderClaims {
    pub issuer: String,
    pub subject: String,
    pub audience: Vec<String>,
    pub authorized_party: Option<String>,
    pub expires: i64,
    pub not_before: Option<i64>,
    pub issued: i64,
}

impl ProviderClaims {
    /// The app the token was made for: its `azp`, or else its one audience; a token for several
    /// audiences names none without an `azp` (OIDC Core 1.0, section 3.1.3.7).
    fn app(&self) -> Option<&str> {
        match (&self.authorized_party, self.audience.as_slice()) {
            (Some(party), _) => Some(party),
            (None, [one]) => Some(one),
            (None, _) => None,
        }
    }

    /// Whether the token may be traded now through `client_id`: made for that app, which is among
    /// its audiences, for a subject a person may be kept by, and current by `now`, give or take
    /// the provider's clock.
    pub fn tradable(&self, client_id: &str, now: i64) -> bool {
        let for_app = self.app() == Some(client_id)
            && self.audience.iter().any(|audience| audience == client_id);
        let subject = !self.subject.is_empty() && self.subject.chars().count() <= SUBJECT_MAX_CHARS;
        let ahead = now.saturating_add(LEEWAY_SECONDS);
        let current = now < self.expires.saturating_add(LEEWAY_SECONDS)
            && self.not_before.is_none_or(|not_before| not_before <= ahead)
            && self.issued <= ahead;
        for_app && subject && current
    }
}

/// Whether a token issued at `issued` came after the person's last sign-out, the whole second
/// `signed_out` falls in: one issued within that second is taken as issued before it.
pub fn after_sign_out(issued: i64, signed_out: Option<i64>) -> bool {
    signed_out.is_none_or(|signed_out| issued > signed_out)
}

/// The first whole second a platform token may be issued at and still count: after the person's
/// last sign-out, and not before its app was added, `added`, the first whole second from then.
pub fn first_second(signed_out: Option<i64>, added: i64) -> i64 {
    signed_out.map_or(added, |signed_out| added.max(signed_out.saturating_add(1)))
}

/// When a platform token issued at `issued` expires: after `lifetime`, never past the provider's
/// token it was traded for; `None` when that leaves it no time.
pub fn expiry(issued: i64, lifetime: TokenLifetime, provider_expires: i64) -> Option<i64> {
    let expires = issued
        .saturating_add(i64::from(lifetime.seconds()))
        .min(provider_expires);
    (expires > issued).then_some(expires)
}

/// The audience of a platform token of `project`: the project's own address on the platform.
pub fn audience(origin: &str, project: &str) -> String {
    format!("{origin}/v1/projects/{project}")
}

/// The claims of a token the platform signs (RFC 9068): the platform as issuer, the project's
/// address as audience, the person's id there as subject, the app or governance client it was
/// issued to, a random id, and when it was issued and expires; a governance token also says when
/// its person authenticated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlatformClaims {
    pub issuer: String,
    pub audience: String,
    pub subject: String,
    pub client_id: String,
    pub id: String,
    pub issued: i64,
    pub expires: i64,
    pub auth_time: Option<i64>,
}

/// What the database holds that a platform token is checked against at `now`: the whole second
/// its person last signed out in, and the first whole second from when its app was added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Standing {
    pub now: i64,
    pub signed_out: Option<i64>,
    pub added: i64,
}

impl PlatformClaims {
    /// The seconds the token still counts for, by `standing`: it has not expired, it was issued
    /// after its person last signed out, and not before its app was last added, so adding a
    /// removed app again revives none of its tokens; `None` once it no longer counts.
    pub fn counts(&self, standing: Standing) -> Option<u64> {
        let counts = self.expires > standing.now
            && after_sign_out(self.issued, standing.signed_out)
            && self.issued >= standing.added;
        counts
            .then(|| u64::try_from(self.expires - standing.now).ok())
            .flatten()
    }

    /// Whether the token lasts no longer than `lifetime` from when it was issued, as every token
    /// this platform issues does: a token forged with a key retired at once then counts, and keeps
    /// a stream open, no longer than that.
    pub fn lasts_at_most(&self, lifetime: TokenLifetime) -> bool {
        self.expires.saturating_sub(self.issued) <= i64::from(lifetime.seconds())
    }
}

#[cfg(test)]
mod tests;
