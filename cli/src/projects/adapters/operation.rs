//! The operation API on the platform listener, with the operator credential as a bearer token.

use link::Link;
use protocol::Sealed;
use serde::{Deserialize, Serialize};

use super::super::domain::NewProject;
use super::super::ports::{Created, Operation, Sealing};
use crate::platform::{self, PlatformError, Request};
use crate::session::Session;

const CREATED: u16 = 201;
const ANSWERED: u16 = 200;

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

/// The operation API's `SealingRequest`.
#[derive(Serialize)]
struct SealingRequestBody<'a> {
    issuer: &'a str,
}

/// The operation API's `Sealing`.
#[derive(Deserialize)]
struct SealingBody {
    key: String,
    public_key: String,
    ticket: String,
}

/// The operation API's `ClientSecret`.
#[derive(Serialize)]
struct ClientSecretBody<'a> {
    issuer: &'a str,
    sealed: &'a Sealed,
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

    async fn sealing(
        &self,
        session: &Session,
        project: &str,
        issuer: &str,
    ) -> Result<Sealing, PlatformError> {
        let path = format!("/v1/projects/{project}/providers/sealing");
        let request = Request {
            method: "POST",
            path: &path,
            bearer: session.credential.expose(),
            body: Some(platform::json(&SealingRequestBody { issuer })?),
            expected: ANSWERED,
        };
        let answer = platform::exchange(&self.link, request).await?;
        let body: SealingBody = platform::read(&answer)?;
        Ok(Sealing {
            key: body.key,
            public_key: body.public_key,
            ticket: body.ticket,
        })
    }

    async fn store_client_secret(
        &self,
        session: &Session,
        project: &str,
        issuer: &str,
        sealed: &Sealed,
    ) -> Result<(), PlatformError> {
        let path = format!("/v1/projects/{project}/providers/client-secret");
        let request = Request {
            method: "PUT",
            path: &path,
            bearer: session.credential.expose(),
            body: Some(platform::json(&ClientSecretBody { issuer, sealed })?),
            expected: CREATED,
        };
        platform::exchange(&self.link, request).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn schemas() -> serde_json::Value {
        let document: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../contracts/external/operation.openapi.json"
        ))
        .unwrap();
        document["components"]["schemas"].clone()
    }

    #[test]
    fn the_documents_project_example_is_read() {
        let schemas = schemas();
        let example = schemas["Project"]["examples"][0].clone();
        let body: ProjectBody = serde_json::from_value(example).unwrap();
        assert!(super::super::super::domain::is_project_id(&body.id));
        assert!(
            body.invitation
                .starts_with(&format!("/console/{}/invitations/", body.id))
        );
        let new = &schemas["NewProject"]["examples"][0];
        let providers: Vec<(String, String)> = new["oidc"]
            .as_array()
            .unwrap()
            .iter()
            .map(|provider| {
                let field = |name: &str| provider[name].as_str().unwrap().to_owned();
                (field("issuer"), field("client_id"))
            })
            .collect();
        let project = NewProject::parse(new["name"].as_str().unwrap(), &providers).unwrap();
        assert_eq!(&serde_json::to_value(project).unwrap(), new);
    }

    #[test]
    fn the_documents_sealing_and_client_secret_examples_are_read_and_written() {
        let schemas = schemas();
        let sealing = &schemas["SealingRequest"]["examples"][0];
        let issuer = sealing["issuer"].as_str().unwrap();
        assert_eq!(
            &serde_json::to_value(SealingRequestBody { issuer }).unwrap(),
            sealing
        );
        let answer: SealingBody =
            serde_json::from_value(schemas["Sealing"]["examples"][0].clone()).unwrap();
        assert_eq!(answer.public_key.len(), 43);
        let secret = &schemas["ClientSecret"]["examples"][0];
        let sealed: Sealed = serde_json::from_value(secret["sealed"].clone()).unwrap();
        let issuer = secret["issuer"].as_str().unwrap();
        let written = serde_json::to_value(ClientSecretBody {
            issuer,
            sealed: &sealed,
        })
        .unwrap();
        assert_eq!(&written, secret);
    }
}
