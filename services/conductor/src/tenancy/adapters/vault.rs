//! `vault`'s credential API, asked with conductor's service key for a project's key and to store a
//! provider's sealed client secret, whose bytes conductor passes on without opening them.

use std::fmt::Write;

use link::{ClientError, Link, Outgoing};
use protocol::{ProjectKey, Purpose, Sealed};

use crate::ids::ProjectId;

use super::super::ports::{CredentialStore, VaultError};

/// The characters a path segment keeps as they are (RFC 3986's unreserved); every other byte is
/// percent-encoded, so an issuer's `/` and `:` stay inside its one segment.
const UNRESERVED: &str = "-._~";

/// `vault`'s answers, as the credential contract declares them.
const KEY: u16 = 200;
const STORED: u16 = 201;
const REPLACED: u16 = 204;
const NOT_THE_FORMAT: u16 = 400;
const SPENT: u16 = 409;
const TOO_LARGE: u16 = 413;
const NOT_OPENED: u16 = 422;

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

impl CredentialStore for VaultApi {
    async fn project_key(&self, project: &ProjectId) -> Result<ProjectKey, VaultError> {
        let path = format!("/v1/projects/{project}/key");
        let answer = self.send("GET", &path, None).await?;
        if answer.status != KEY {
            return Err(VaultError::Unavailable);
        }
        answer.json().map_err(|_| VaultError::Unavailable)
    }

    async fn store_client_secret(
        &self,
        project: &ProjectId,
        issuer: &str,
        sealed: &Sealed,
    ) -> Result<(), VaultError> {
        let path = format!(
            "/v1/projects/{project}/credentials/{}/{}",
            Purpose::OidcClient.as_str(),
            segment(issuer)
        );
        let body = serde_json::to_vec(sealed).map_err(|_| VaultError::NotTheFormat)?;
        let answer = self.send("PUT", &path, Some(body)).await?;
        stored(answer.status)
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
