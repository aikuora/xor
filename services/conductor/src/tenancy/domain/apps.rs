//! The apps a project trusts at each of its providers: who added each and when, why one cannot be
//! added, and how an app proves it is one, by the secret whose SHA-256 the project keeps.

use crate::ids::PersonId;

use super::providers::{is_client_id, is_issuer};

/// An app of one of the project's providers, as the governance API lists it: who added it, and
/// when, RFC 3339 in UTC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub issuer: String,
    pub client_id: String,
    pub added_by: PersonId,
    pub added_at: String,
}

/// Why an app cannot be added.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRefusal {
    /// The project does not trust its issuer.
    Untrusted,
    /// A project lists it at that issuer already, this one or another.
    Listed,
    /// It is the project's own platform client there, whose tokens sign its project admins in.
    PlatformClient,
}

/// An app's client id as the project keeps it at an issuer: the SHA-256 of the secret it was given
/// beside that of the secret presented, both as PostgreSQL computes them, and the first whole
/// second, since the Unix epoch, from when it was added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSecret {
    pub issuer: String,
    pub kept: Vec<u8>,
    pub presented: Vec<u8>,
    pub added: i64,
}

impl AppSecret {
    /// Whether the presented secret is the app's: its SHA-256 compared in constant time, so how
    /// long the comparison takes says nothing of how much of it matched.
    pub fn matches(&self) -> bool {
        let (kept, presented) = (&self.kept, &self.presented);
        let differ = kept
            .iter()
            .zip(presented)
            .fold(0_u8, |differ, (one, other)| differ | (one ^ other));
        std::hint::black_box(differ) == 0 && kept.len() == presented.len() && !kept.is_empty()
    }
}

/// Whether `issuer` and `client_id` name an app: an issuer a project may trust, and a client id of
/// printable characters without whitespace, as a trusted provider's.
pub fn is_app(issuer: &str, client_id: &str) -> bool {
    is_issuer(issuer) && is_client_id(client_id)
}
