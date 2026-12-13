//! `conductor`'s builds, for this sandbox's one project. Asking for the next build changes nothing,
//! so a build whose process stopped before reporting is handed out again.

use link::{ClientError, Link, Outgoing};

use super::super::domain::{Build, Outcome};
use super::super::ports::{BuildSource, PortError};

const HANDED_OUT: u16 = 200;
const NOTHING_WAITS: u16 = 204;
/// Room for the JSON around a bundle of the largest size.
const ANSWER_LIMIT_BYTES: usize = protocol::BUNDLE_MAX_BYTES * 2;

pub struct ConductorBuilds {
    client: Link,
    project_id: String,
}

impl ConductorBuilds {
    pub fn new(base: &str, project_id: &str) -> Result<Self, ClientError> {
        Ok(Self {
            client: Link::new(base)?.with_answer_limit(ANSWER_LIMIT_BYTES),
            project_id: project_id.to_owned(),
        })
    }
}

fn unavailable(error: &dyn std::fmt::Display) -> PortError {
    PortError(error.to_string())
}

impl BuildSource for ConductorBuilds {
    async fn next(&self) -> Result<Option<Build>, PortError> {
        let path = format!("/internal/v1/projects/{}/builds/next", self.project_id);
        let ask = Outgoing {
            method: "GET",
            path: &path,
            bearer: None,
            body: None,
        };
        let answer = self
            .client
            .send(ask)
            .await
            .map_err(|error| unavailable(&error))?;
        match answer.status {
            NOTHING_WAITS => Ok(None),
            HANDED_OUT => {
                let build: protocol::Build = answer.json().map_err(|error| unavailable(&error))?;
                Ok(Some(Build {
                    version_id: build.version_id,
                    bundle: build.bundle,
                }))
            }
            other => Err(unavailable(&format!("conductor answered {other}"))),
        }
    }

    async fn report(&self, version_id: &str, outcome: Outcome) -> Result<(), PortError> {
        let path = format!(
            "/internal/v1/projects/{}/builds/{version_id}",
            self.project_id
        );
        let result = match outcome {
            Outcome::Manifest(manifest) => protocol::BuildResult {
                manifest: Some(manifest),
                refusal: None,
            },
            Outcome::Refused(reason) => protocol::BuildResult {
                manifest: None,
                refusal: Some(reason.chars().take(protocol::REFUSAL_MAX_CHARS).collect()),
            },
        };
        crate::conductor::store(&self.client, &path, &result)
            .await
            .map_err(PortError)
    }
}
