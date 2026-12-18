//! `vault`'s credential API, asked with conductor's service key: a project's key, and storing or
//! deleting one sealed credential, whose bytes conductor passes on without opening them. Tenancy
//! stores each provider's client secret through it, and credentials each connector's credential.

use std::fmt::Write;

use link::{ClientError, Link, Outgoing};
use protocol::{ProjectKey, Purpose, Sealed};

use crate::ids::ProjectId;

/// The characters a path segment keeps as they are (RFC 3986's unreserved); every other byte is
/// percent-encoded, so an issuer's `/` and `:` stay inside its one segment.
const UNRESERVED: &str = "-._~";

/// `vault`'s answers, as the credential contract declares them.
const KEY: u16 = 200;
const STORED: u16 = 201;
const REPLACED: u16 = 204;
const DELETED: u16 = 204;
const NOT_THE_FORMAT: u16 = 400;
const MISSING: u16 = 404;
const SPENT: u16 = 409;
const TOO_LARGE: u16 = 413;
const NOT_OPENED: u16 = 422;

/// Why `vault` did not do what was asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum VaultError {
    #[error("the credential store refused it: not one sealed credential of the format")]
    NotTheFormat,
    #[error(
        "the credential store refused it: over {} bytes",
        protocol::SEALED_MAX_BYTES
    )]
    TooLarge,
    #[error(
        "the credential store refused it: it does not open as this entry of this project with the project's key"
    )]
    NotOpened,
    #[error("the credential store refused it: its ticket was already spent")]
    Spent,
    #[error("the credential store could not be reached or failed")]
    Unavailable,
}

#[derive(Clone)]
pub struct VaultApi {
    client: Link,
    /// conductor's service key, sent as the bearer credential.
    key: String,
}

impl VaultApi {
    /// `vault` at `base`, asked with conductor's service `key`.
    ///
    /// # Errors
    ///
    /// When `base` is not an http or https URL.
    pub fn new(base: &str, key: &str) -> Result<Self, ClientError> {
        Link::new(base).map(|client| Self {
            client,
            key: key.to_owned(),
        })
    }

    async fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<link::Answer, VaultError> {
        let outgoing = Outgoing {
            method,
            path,
            bearer: Some(&self.key),
            body,
        };
        self.client
            .send(outgoing)
            .await
            .map_err(|_| VaultError::Unavailable)
    }

    /// The project's public key for sealing, and its id, made on the project's first ask.
    ///
    /// # Errors
    ///
    /// When `vault` cannot be reached or answers anything else.
    pub async fn project_key(&self, project: &ProjectId) -> Result<ProjectKey, VaultError> {
        let path = format!("/v1/projects/{project}/key");
        let answer = self.send("GET", &path, None).await?;
        if answer.status != KEY {
            return Err(VaultError::Unavailable);
        }
        answer.json().map_err(|_| VaultError::Unavailable)
    }

    /// Stores `sealed` as `project`'s credential of `purpose` named `name`, in place of any.
    ///
    /// # Errors
    ///
    /// `vault`'s refusal.
    pub async fn store(
        &self,
        project: &ProjectId,
        (purpose, name): (Purpose, &str),
        sealed: &Sealed,
    ) -> Result<(), VaultError> {
        let body = serde_json::to_vec(sealed).map_err(|_| VaultError::NotTheFormat)?;
        let path = entry(project, purpose, name);
        let answer = self.send("PUT", &path, Some(body)).await?;
        stored(answer.status)
    }

    /// Deletes `project`'s credential of `purpose` named `name`; one `vault` never stored counts as
    /// deleted, since nothing of it is left to open.
    ///
    /// # Errors
    ///
    /// When `vault` cannot be reached or did not delete it.
    pub async fn delete(
        &self,
        project: &ProjectId,
        (purpose, name): (Purpose, &str),
    ) -> Result<(), VaultError> {
        let path = entry(project, purpose, name);
        match self.send("DELETE", &path, None).await?.status {
            DELETED | MISSING => Ok(()),
            _ => Err(VaultError::Unavailable),
        }
    }
}

/// The path of one sealed credential's entry.
fn entry(project: &ProjectId, purpose: Purpose, name: &str) -> String {
    format!(
        "/v1/projects/{project}/credentials/{}/{}",
        purpose.as_str(),
        segment(name)
    )
}

/// `text` as one path segment.
fn segment(text: &str) -> String {
    text.bytes().fold(String::new(), |mut encoded, byte| {
        if byte.is_ascii_alphanumeric() || UNRESERVED.as_bytes().contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            // Writing to a `String` cannot fail.
            let _ = write!(encoded, "%{byte:02X}");
        }
        encoded
    })
}

/// What `vault`'s answer to storing a sealed credential means for conductor.
fn stored(status: u16) -> Result<(), VaultError> {
    match status {
        STORED | REPLACED => Ok(()),
        NOT_THE_FORMAT => Err(VaultError::NotTheFormat),
        SPENT => Err(VaultError::Spent),
        TOO_LARGE => Err(VaultError::TooLarge),
        NOT_OPENED => Err(VaultError::NotOpened),
        _ => Err(VaultError::Unavailable),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_issuer_is_one_path_segment() {
        assert_eq!(
            segment("https://accounts.acme.example/tenant-1?x=é"),
            "https%3A%2F%2Faccounts.acme.example%2Ftenant-1%3Fx%3D%C3%A9"
        );
        assert_eq!(segment("a-b.c_d~e"), "a-b.c_d~e");
    }

    #[test]
    fn each_refusal_of_vault_has_its_own_meaning() {
        assert_eq!(stored(201), Ok(()));
        assert_eq!(stored(204), Ok(()));
        for (status, meaning) in [
            (400, VaultError::NotTheFormat),
            (409, VaultError::Spent),
            (413, VaultError::TooLarge),
            (422, VaultError::NotOpened),
            (401, VaultError::Unavailable),
            (403, VaultError::Unavailable),
            (500, VaultError::Unavailable),
        ] {
            assert_eq!(stored(status), Err(meaning), "{status}");
        }
    }
}
