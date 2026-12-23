//! `conductor`'s builds, for this sandbox's one project. Asking for the next build changes nothing,
//! so a build whose process stopped before reporting is handed out again. A build that kept its
//! version sends its component, then its result naming the component's SHA-256, in two requests;
//! when either fails the version still builds, and is handed out again.

use link::Link;
use protocol::{BuildResult, COMPONENT_MEDIA_TYPE};

use super::super::domain::{Build, Outcome};
use super::super::ports::{BuildSource, PortError};

const HANDED_OUT: u16 = 200;
const NOTHING_WAITS: u16 = 204;
const STORED: u16 = 204;
/// Room for the JSON around a bundle of the largest size.
const ANSWER_LIMIT_BYTES: usize = protocol::BUNDLE_MAX_BYTES * 2;

pub struct ConductorBuilds {
    client: Link,
    project_id: String,
}

impl ConductorBuilds {
    /// `conductor` through `client`, for the project `project_id`.
    pub fn new(client: Link, project_id: &str) -> Self {
        Self {
            client: client.with_answer_limit(ANSWER_LIMIT_BYTES),
            project_id: project_id.to_owned(),
        }
    }
}

fn unavailable(error: &dyn std::fmt::Display) -> PortError {
    PortError(error.to_string())
}

impl BuildSource for ConductorBuilds {
    async fn next(&self) -> Result<Option<Build>, PortError> {
        let path = format!("/internal/v1/projects/{}/builds/next", self.project_id);
        let answer = crate::conductor::read(&self.client, &path)
            .await
            .map_err(PortError)?;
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
            Outcome::Manifest {
                manifest,
                component,
            } => {
                let component_sha256 = crate::digest::sha256(&component);
                self.send(&path, component).await?;
                BuildResult {
                    manifest: Some(manifest),
                    component_sha256: Some(component_sha256),
                    refusal: None,
                }
            }
            Outcome::Refused(reason) => BuildResult {
                manifest: None,
                component_sha256: None,
                refusal: Some(reason.chars().take(protocol::REFUSAL_MAX_CHARS).collect()),
            },
        };
        crate::conductor::store(&self.client, &path, &result)
            .await
            .map_err(PortError)
    }
}

impl ConductorBuilds {
    /// Sends `component` for the build at `path`, which `conductor` keeps while it builds.
    async fn send(&self, path: &str, component: Vec<u8>) -> Result<(), PortError> {
        let answer = self
            .client
            .put(
                &format!("{path}/component"),
                COMPONENT_MEDIA_TYPE,
                component,
            )
            .await
            .map_err(|error| unavailable(&error))?;
        if answer.status == STORED {
            Ok(())
        } else {
            Err(unavailable(&format!(
                "conductor answered {} to the component",
                answer.status
            )))
        }
    }
}

#[cfg(test)]
mod tests;
