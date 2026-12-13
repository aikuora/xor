//! The operation API on the platform listener, with the operator credential as a bearer token.

use link::Link;
use serde::Deserialize;

use super::super::domain::NewProject;
use super::super::ports::{Created, Operation};
use crate::platform::{self, PlatformError, Request};
use crate::session::Session;

const CREATED: u16 = 201;

pub struct OperationApi {
    link: Link,
}

impl OperationApi {
    pub fn new(link: Link) -> Self {
        Self { link }
    }
}

/// The operation API's `Project`.
#[derive(Deserialize)]
struct ProjectBody {
    id: String,
    invitation: String,
}

impl Operation for OperationApi {
    async fn create_project(
        &self,
        session: &Session,
        project: &NewProject,
    ) -> Result<Created, PlatformError> {
        let request = Request {
            method: "POST",
            path: "/v1/projects",
            bearer: session.credential.expose(),
            body: Some(platform::json(project)?),
            expected: CREATED,
        };
        let answer = platform::exchange(&self.link, request).await?;
        let body: ProjectBody = platform::read(&answer)?;
        Ok(Created {
            id: body.id,
            invitation: body.invitation,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_documents_project_example_is_read() {
        let document: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../contracts/external/operation.openapi.json"
        ))
        .unwrap();
        let example = document["components"]["schemas"]["Project"]["examples"][0].clone();
        let body: ProjectBody = serde_json::from_value(example).unwrap();
        assert!(super::super::super::domain::is_project_id(&body.id));
        assert!(body.invitation.starts_with("/invitations/"));
        let new = &document["components"]["schemas"]["NewProject"]["examples"][0];
        let oidc: Vec<String> = serde_json::from_value(new["oidc"].clone()).unwrap();
        let project = NewProject::parse(new["name"].as_str().unwrap(), &oidc).unwrap();
        assert_eq!(&serde_json::to_value(project).unwrap(), new);
    }
}
