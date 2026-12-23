//! Who the issuer signs in, as the control port sets them, and the codes it gave: each person by
//! subject, with the projects their role claim names, whether they are disabled, and when they last
//! authenticated; each code once, for 60 seconds, bound to its client's redirect address, its PKCE
//! challenge and its nonce.

use std::collections::HashMap;
use std::sync::Mutex;

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// How long a code may be traded.
const CODE_SECONDS: i64 = 60;

/// A person the control port set.
#[derive(Debug, Clone, Default)]
struct Person {
    projects: Vec<String>,
    disabled: bool,
    /// When they last authenticated, in seconds since the Unix epoch; `None` before their first.
    authenticated_at: Option<i64>,
}

/// What a code was given for.
#[derive(Debug, Clone)]
pub struct Given {
    pub subject: String,
    pub redirect_uri: String,
    /// The S256 challenge of the verifier that trades it.
    pub challenge: String,
    pub nonce: Option<String>,
    pub auth_time: i64,
}

/// A code, and until when it may be traded.
struct Code {
    given: Given,
    expires_at: i64,
}

/// The people and the codes, each behind its own lock.
#[derive(Default)]
pub struct People {
    people: Mutex<HashMap<String, Person>>,
    codes: Mutex<HashMap<String, Code>>,
}

impl People {
    /// Sets `subject`'s projects and whether they are disabled, keeping when they authenticated.
    pub fn set(&self, subject: &str, projects: Vec<String>, disabled: bool) {
        if let Ok(mut people) = self.people.lock() {
            let person = people.entry(subject.to_owned()).or_default();
            person.projects = projects;
            person.disabled = disabled;
        }
    }

    /// Signs `subject` in at `now`: when they authenticated, again now when `fresh` or the first
    /// time; `None` for someone unknown or disabled.
    pub fn sign_in(&self, subject: &str, fresh: bool, now: i64) -> Option<i64> {
        let mut people = self.people.lock().ok()?;
        let person = people.get_mut(subject).filter(|person| !person.disabled)?;
        let authenticated_at = match person.authenticated_at {
            Some(at) if !fresh => at,
            _ => now,
        };
        person.authenticated_at = Some(authenticated_at);
        Some(authenticated_at)
    }

    /// The projects `subject`'s role claim names while they are signed in; `None` once unknown or
    /// disabled.
    pub fn projects(&self, subject: &str) -> Option<Vec<String>> {
        let people = self.people.lock().ok()?;
        let person = people.get(subject).filter(|person| !person.disabled)?;
        Some(person.projects.clone())
    }

    /// Keeps `code` for what it was `given` for, from `now`, dropping the codes already expired.
    pub fn give(&self, code: &str, given: Given, now: i64) {
        if let Ok(mut codes) = self.codes.lock() {
            codes.retain(|_, kept| kept.expires_at > now);
            let expires_at = now + CODE_SECONDS;
            codes.insert(code.to_owned(), Code { given, expires_at });
        }
    }

    /// What `code` was given for, taken once, when it is live at `now`, for `redirect_uri`, and
    /// `verifier` is its challenge's.
    pub fn trade(
        &self,
        code: &str,
        (redirect_uri, verifier): (&str, &str),
        now: i64,
    ) -> Option<Given> {
        let kept = self.codes.lock().ok()?.remove(code)?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let matches = kept.given.redirect_uri == redirect_uri && kept.given.challenge == challenge;
        (kept.expires_at > now && matches).then_some(kept.given)
    }

    /// Moves `subject`'s last authentication to `at`, for a test that needs it older.
    #[cfg(test)]
    pub fn authenticated(&self, subject: &str, at: i64) {
        if let Ok(mut people) = self.people.lock()
            && let Some(person) = people.get_mut(subject)
        {
            person.authenticated_at = Some(at);
        }
    }
}
