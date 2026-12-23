//! The callers of conductor's internal APIs, without I/O: `sandbox`'s main process and `egress`,
//! each known by the SHA-256 of the key of its pair with conductor, so neither key is kept; and each
//! project's process, known by its project's own key, the HMAC-SHA256 of the project's id under
//! `sandbox`'s key, which `sandbox` derives the same way, so conductor keeps no state for them.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit as _, Mac as _};
use sha2::{Digest as _, Sha256};

/// The bytes of a project's own key, an HMAC-SHA256.
const PROJECT_KEY_BYTES: usize = 32;
/// Where the routes of one project begin; its id is the next segment of the path.
const PROJECT_ROUTES: &str = "/internal/v1/projects/";
/// The list of projects with work, which `sandbox`'s main process asks for.
const WORK_INDEX: &str = "/internal/v1/work/projects";
/// The record's routes, each with what is below it, which `egress` asks.
const RECORD_ROUTES: [&str; 2] = ["/internal/v1/records", "/internal/v1/model-calls"];

/// Who a route answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Expected<'a> {
    /// `sandbox`'s main process.
    Sandbox,
    /// `egress`.
    Egress,
    /// The process of the project whose id the path names as this text.
    Project(&'a str),
}

impl<'a> Expected<'a> {
    /// The caller the route at `path` answers; `None` for a path of no internal route.
    pub fn of(path: &'a str) -> Option<Self> {
        if let Some(rest) = path.strip_prefix(PROJECT_ROUTES) {
            let project = rest.split('/').next().filter(|id| !id.is_empty())?;
            return Some(Self::Project(project));
        }
        if path == WORK_INDEX {
            return Some(Self::Sandbox);
        }
        let below = |route: &str| {
            path.strip_prefix(route)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        };
        RECORD_ROUTES.into_iter().any(below).then_some(Self::Egress)
    }
}

/// Why a request is refused before conductor does anything else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No key, or one that is no caller's and not of a project key's form.
    Unknown,
    /// Another caller's key: `sandbox`'s, `egress`'s, or a project's own key, which is any key of a
    /// project key's form, on a route that is not that project's.
    Other,
}

/// A caller known by the hash of its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Known {
    Sandbox,
    Egress,
}

/// Every caller of the internal APIs.
#[derive(Clone)]
pub struct Callers {
    sandbox: Vec<u8>,
    egress: Vec<u8>,
    /// HMAC-SHA256 under `sandbox`'s key, the root of every project's own key.
    projects: Hmac<Sha256>,
}

impl Callers {
    /// The callers whose pairs with conductor have these keys; `None` when both are the same key,
    /// which could not tell one caller from the other.
    pub fn new(sandbox_key: &str, egress_key: &str) -> Option<Self> {
        let (sandbox, egress) = (hash(sandbox_key), hash(egress_key));
        if sandbox == egress {
            return None;
        }
        Some(Self {
            sandbox,
            egress,
            projects: Hmac::new_from_slice(sandbox_key.as_bytes()).ok()?,
        })
    }

    /// Admits a request whose bearer credential is `presented` only from the caller `expected`:
    /// a project's process only with its own project's key, checked in constant time by the MAC
    /// itself, and `sandbox` and `egress` only with the keys of their own pairs.
    ///
    /// # Errors
    ///
    /// `Unknown` without a key, or with one that is no caller's; `Other` with another caller's.
    pub fn admit(&self, presented: Option<&str>, expected: Expected<'_>) -> Result<(), Refusal> {
        let key = presented.ok_or(Refusal::Unknown)?;
        let tag = project_key(key);
        if let (Expected::Project(project), Some(tag)) = (expected, &tag) {
            let mac = self.projects.clone().chain_update(project.as_bytes());
            if mac.verify_slice(tag).is_ok() {
                return Ok(());
            }
        }
        match (self.known(key), expected) {
            (Some(Known::Sandbox), Expected::Sandbox) | (Some(Known::Egress), Expected::Egress) => {
                Ok(())
            }
            (Some(_), _) => Err(Refusal::Other),
            // Any project's key has this form, and none other does. On a project's route its own
            // project's was checked above; off one there is no project to check it against. Either
            // way it may be a project's own key, so it is refused as another caller's.
            (None, _) if tag.is_some() => Err(Refusal::Other),
            (None, _) => Err(Refusal::Unknown),
        }
    }

    /// The caller whose key hashes as `key` does, if any.
    fn known(&self, key: &str) -> Option<Known> {
        let presented = hash(key);
        if presented == self.sandbox {
            Some(Known::Sandbox)
        } else if presented == self.egress {
            Some(Known::Egress)
        } else {
            None
        }
    }
}

fn hash(key: &str) -> Vec<u8> {
    Sha256::digest(key.as_bytes()).to_vec()
}

/// The bytes of `key` when it has a project key's form, 32 bytes in unpadded base64url.
fn project_key(key: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(key)
        .ok()
        .filter(|bytes| bytes.len() == PROJECT_KEY_BYTES)
}

#[cfg(test)]
mod tests;
