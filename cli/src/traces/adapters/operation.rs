//! The operation API's session routes on the platform listener, with the operator credential as a
//! bearer token.

use link::Link;
use serde::de::DeserializeOwned;

use super::super::domain::{SessionId, SessionTrace, Sessions};
use super::super::ports::Operation;
use crate::platform::{self, PlatformError, Request};
use crate::session::Session;

const ANSWERED: u16 = 200;

pub struct OperationApi {
    link: Link,
}

impl OperationApi {
    pub fn new(link: Link) -> Self {
        Self { link }
    }
}

impl OperationApi {
    /// The answer to `GET path`, read as `T`.
    async fn read<T: DeserializeOwned>(
        &self,
        session: &Session,
        path: &str,
    ) -> Result<T, PlatformError> {
        let request = Request {
            method: "GET",
            path,
            bearer: session.credential.expose(),
            body: None,
            expected: ANSWERED,
        };
        let answer = platform::exchange(&self.link, request).await?;
        platform::read(&answer)
    }
}

impl Operation for OperationApi {
    async fn sessions(
        &self,
        session: &Session,
        project: &str,
        limit: Option<u8>,
    ) -> Result<Sessions, PlatformError> {
        let path = match limit {
            Some(limit) => format!("/v1/projects/{project}/sessions?limit={limit}"),
            None => format!("/v1/projects/{project}/sessions"),
        };
        self.read(session, &path).await
    }

    async fn trace(
        &self,
        session: &Session,
        project: &str,
        id: &SessionId,
    ) -> Result<SessionTrace, PlatformError> {
        let path = format!("/v1/projects/{project}/sessions/{}/trace", id.as_str());
        self.read(session, &path).await
    }
}

#[cfg(test)]
mod tests;
