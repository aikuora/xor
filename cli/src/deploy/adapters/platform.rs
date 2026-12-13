//! The platform listener's operation API, for a deploy credential, and its deploy API, with that
//! credential as a bearer token.

use link::Link;
use serde::{Deserialize, Serialize};

use super::super::domain::Version;
use super::super::ports::Platform;
use crate::platform::{self, PlatformError, Request};
use crate::session::{Credential, Session};

const CREATED: u16 = 201;
const ACCEPTED: u16 = 202;
const ANSWERED: u16 = 200;

pub struct PlatformApi {
    link: Link,
}

impl PlatformApi {
    pub fn new(link: Link) -> Self {
        Self { link }
    }
}

/// The operation API's `DeployCredential`; when it expires does not matter to one deploy.
#[derive(Deserialize)]
struct DeployCredentialBody {
    credential: String,
}

/// The deploy API's `NewVersion`.
#[derive(Serialize)]
struct NewVersionBody {
    bundle: String,
}

/// The deploy API's `VersionAccepted`.
#[derive(Deserialize)]
struct AcceptedBody {
    version: u32,
}

impl Platform for PlatformApi {
    async fn deploy_credential(
        &self,
        session: &Session,
        project: &str,
    ) -> Result<Credential, PlatformError> {
        let path = format!("/v1/projects/{project}/deploy-credentials");
        let request = Request {
            method: "POST",
            path: &path,
            bearer: session.credential.expose(),
            body: None,
            expected: CREATED,
        };
        let answer = platform::exchange(&self.link, request).await?;
        let body: DeployCredentialBody = platform::read(&answer)?;
        Credential::parse(&body.credential)
            .map_err(|error| PlatformError::Unexpected(error.to_string()))
    }

    async fn upload(
        &self,
        credential: &Credential,
        project: &str,
        bundle: String,
    ) -> Result<u32, PlatformError> {
        let path = format!("/v1/projects/{project}/versions");
        let request = Request {
            method: "POST",
            path: &path,
            bearer: credential.expose(),
            body: Some(platform::json(&NewVersionBody { bundle })?),
            expected: ACCEPTED,
        };
        let answer = platform::exchange(&self.link, request).await?;
        Ok(platform::read::<AcceptedBody>(&answer)?.version)
    }

    async fn version(
        &self,
        credential: &Credential,
        project: &str,
        number: u32,
    ) -> Result<Version, PlatformError> {
        let path = format!("/v1/projects/{project}/versions/{number}");
        let request = Request {
            method: "GET",
            path: &path,
            bearer: credential.expose(),
            body: None,
            expected: ANSWERED,
        };
        let answer = platform::exchange(&self.link, request).await?;
        platform::read(&answer)
    }
}

#[cfg(test)]
mod tests;
