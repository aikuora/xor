//! The operation API: what an operator asks of the platform, with the credential `conductor
//! install` made: projects, and the credentials that let a builder deploy one, each for the person
//! the operator names or for no one. Each provider's client secret has its own routes, in
//! `providers`.

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{
    PlatformError, Sent, bearer, internal, json_body, json_typed, platform_error, vault_status,
};
use crate::ids::{OperatorId, ProjectId};
use crate::platform::Platform;

use super::super::application::{
    ProjectAsked, TenancyError, create_project, issue_deploy_credential, operator, owned,
};
use super::super::domain::invitation_path;
use super::providers;

/// An identity provider a project trusts: its issuer, and the platform's client id there.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = TrustedProvider, examples(json!({
    "issuer": "https://accounts.acme.example",
    "client_id": "xor-acme-notes"
})))]
pub struct ProviderBody {
    /// The OIDC issuer, an `https://` URL, or an `http://localhost` one on a platform on one
    /// machine whose operator allows it.
    #[schema(min_length = 1, max_length = 255)]
    pub issuer: String,
    /// The platform's client id at that provider: printable, without whitespace.
    #[schema(min_length = 1, max_length = 255, pattern = r"^[^\s\x00-\x1f\x7f]+$")]
    pub client_id: String,
}

/// A project to make: its name, the identity providers it trusts to sign its people in, and whether
/// the builder's team governs it, each set only now.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = NewProject, examples(
    json!({
        "name": "acme-notes",
        "oidc": [{"issuer": "https://accounts.acme.example", "client_id": "xor-acme-notes"}]
    }),
    json!({"name": "acme-team", "team": true})
))]
pub struct NewProjectBody {
    #[schema(min_length = 1, max_length = 64)]
    pub name: String,
    /// The OIDC providers the project trusts, each issuer named once: at least one for a project
    /// whose admins redeem its invitation; any for a team project, whose providers are for its end
    /// users alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[schema(max_items = 8)]
    pub oidc: Vec<ProviderBody>,
    /// Whether the builder's team governs the project: its admins sign in at the engine's team
    /// issuer alone, are the people whose role claim names the project, and no invitation is made.
    /// Refused on an engine without a team issuer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[schema(default = false)]
    pub team: bool,
}

/// A project just made, and, unless the team governs it, the path of its first project admin's
/// invitation, a page of the project's console below the platform's address; the invitation is
/// shown only now.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Project, examples(
    json!({
        "id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
        "invitation": "/console/0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01/invitations/5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94"
    }),
    json!({"id": "6b1d2f0c-9a01-4c4e-9d55-0b0e7f4e7c55"})
))]
pub struct ProjectBody {
    #[schema(format = "uuid")]
    pub id: String,
    /// Absent for a team project, which has no invitation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invitation: Option<String>,
}

/// Whom a deploy credential deploys for: a person, by the issuer that vouches for them and their
/// subject there.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = Deployer, examples(json!({
    "issuer": "https://accounts.acme.example",
    "subject": "248289761001"
})))]
pub struct DeployerBody {
    /// The team issuer, on a project the builder's team governs, or an identity provider the
    /// project trusts.
    #[schema(min_length = 1, max_length = 255)]
    pub issuer: String,
    /// The person's subject at that issuer: printable characters.
    #[schema(min_length = 1, max_length = 255)]
    pub subject: String,
}

/// What a deploy credential is asked with: the person who deploys with it, whom the engine finds or
/// adds by issuer and subject and every version deployed with it names; or no one, as a deploy from
/// CI asks, the same as an empty body.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = NewDeployCredential, examples(
    json!({"person": {"issuer": "https://accounts.acme.example", "subject": "248289761001"}}),
    json!({})
))]
pub struct NewDeployCredentialBody {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub person: Option<DeployerBody>,
}

/// A credential that lets a builder deploy one project until it expires, shown only now.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = DeployCredential, examples(json!({
    "credential": "11111111-2222-4333-8444-555555555555",
    "expires_at": "2026-12-12T23:00:00Z"
})))]
pub struct DeployCredentialBody {
    pub credential: String,
    #[schema(format = "date-time")]
    pub expires_at: String,
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(create_handler))
        .routes(routes!(credential_handler))
        .merge(providers::router())
}

pub fn refusal(error: &TenancyError) -> Response {
    let status = match error {
        TenancyError::Unauthorized => StatusCode::UNAUTHORIZED,
        TenancyError::NotFound | TenancyError::Untrusted => StatusCode::NOT_FOUND,
        TenancyError::Invalid(_) => StatusCode::BAD_REQUEST,
        TenancyError::NoTeamIssuer | TenancyError::Deployer => StatusCode::UNPROCESSABLE_ENTITY,
        TenancyError::SecretStored | TenancyError::OtherTicket => StatusCode::CONFLICT,
        TenancyError::Vault(refused) => vault_status(*refused),
        TenancyError::Store(_) => return internal(),
    };
    platform_error(status, error.to_string())
}

/// The project `project` names, when the operator whose credential `headers` carry made it, as
/// every operation route about a project asks; otherwise the answer refusing it.
pub async fn operated_project(
    platform: &Platform,
    headers: &HeaderMap,
    project: &str,
) -> Result<ProjectId, Response> {
    operated_by(platform, headers, project)
        .await
        .map(|(_, project)| project)
}

/// The operator whose credential `headers` carry and the project `project` names, once that
/// operator made it; otherwise the answer refusing it.
pub async fn operated_by(
    platform: &Platform,
    headers: &HeaderMap,
    project: &str,
) -> Result<(OperatorId, ProjectId), Response> {
    let refused = |error: TenancyError| match error {
        TenancyError::Unauthorized => {
            platform_error(StatusCode::UNAUTHORIZED, "no valid operator credential")
        }
        TenancyError::Store(_) => internal(),
        _ => platform_error(StatusCode::NOT_FOUND, "no such project of this operator"),
    };
    let secret = bearer(headers).unwrap_or_default();
    let parsed = ProjectId::parse(project).map_err(|_| TenancyError::NotFound);
    let project = match parsed {
        Ok(project) => project,
        Err(error) => return Err(refused(error)),
    };
    let operator = owned(&platform.tenancy, secret, &project)
        .await
        .map_err(refused)?;
    Ok((operator, project))
}

/// The operator whose credential `headers` carry, as every operation route that names no project
/// asks; otherwise the answer refusing it.
pub async fn operating(platform: &Platform, headers: &HeaderMap) -> Result<OperatorId, Response> {
    let secret = bearer(headers).unwrap_or_default();
    operator(&platform.tenancy, secret)
        .await
        .map_err(|error| match error {
            TenancyError::Store(_) => internal(),
            _ => platform_error(StatusCode::UNAUTHORIZED, "no valid operator credential"),
        })
}

/// Makes a project for the operator, with the invitation of its first project admin unless the
/// builder's team governs it.
#[utoipa::path(
    post,
    path = "/v1/projects",
    operation_id = "createProject",
    security(("operator" = [])),
    request_body = NewProjectBody,
    responses(
        (status = 201, description = "Made.", body = ProjectBody),
        (status = 400, description = "The name or an identity provider is not valid, or the provider is at `http://localhost` and this platform does not allow local issuers.", body = PlatformError),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 422, description = "A team project, on an engine with no team issuer.", body = PlatformError),
    ),
)]
async fn create_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Json(body): Json<NewProjectBody>,
) -> Response {
    let secret = bearer(&headers).unwrap_or_default();
    let providers: Vec<(String, String)> = body
        .oidc
        .into_iter()
        .map(|provider| (provider.issuer, provider.client_id))
        .collect();
    let asked = ProjectAsked {
        name: &body.name,
        providers: &providers,
        team: body.team,
    };
    let stores = (&platform.tenancy, &platform.record);
    match create_project(stores, secret, &asked, platform.issuers).await {
        Ok(created) => (
            StatusCode::CREATED,
            Json(ProjectBody {
                id: created.project.to_string(),
                invitation: (created.invitation_token.as_deref())
                    .map(|token| invitation_path(&created.project, token)),
            }),
        )
            .into_response(),
        Err(error) => refusal(&error),
    }
}

/// Makes a credential that lets a builder deploy the project for an hour, for the person it names,
/// recorded with that person, or for no one.
#[utoipa::path(
    post,
    path = "/v1/projects/{project}/deploy-credentials",
    operation_id = "createDeployCredential",
    security(("operator" = [])),
    params(("project" = String, Path, format = "uuid")),
    request_body = Option<NewDeployCredentialBody>,
    responses(
        (status = 201, description = "Made; it expires in an hour.", body = DeployCredentialBody),
        (status = 400, description = "Not one such request, or the person's subject is not 1 to 255 printable characters.", body = PlatformError),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 404, description = "No such project of this operator.", body = PlatformError),
        (status = 413, description = "The body is too large.", body = PlatformError),
        (status = 415, description = "A body that is not `application/json`.", body = PlatformError),
        (status = 422, description = "The person is of neither the team issuer, on a project the builder's team governs, nor an identity provider the project trusts.", body = PlatformError),
    ),
)]
async fn credential_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path(project): Path<String>,
    body: Sent,
) -> Response {
    let person = match deployer_of(&headers, body) {
        Ok(person) => person,
        Err(refused) => return refused,
    };
    let secret = bearer(&headers).unwrap_or_default();
    let Ok(project) = ProjectId::parse(&project) else {
        return refusal(&TenancyError::NotFound);
    };
    let deployer = person
        .as_ref()
        .map(|person| (person.issuer.as_str(), person.subject.as_str()));
    let stores = (&platform.tenancy, &platform.identity, &platform.record);
    match issue_deploy_credential(stores, secret, &project, deployer).await {
        Ok(credential) => (
            StatusCode::CREATED,
            Json(DeployCredentialBody {
                credential: credential.secret,
                expires_at: credential.expires_at,
            }),
        )
            .into_response(),
        Err(error) => refusal(&error),
    }
}

/// The person a deploy credential is asked for, if its body names one: an empty body names no one,
/// whatever its type, as a client that sends no body may still say it is JSON, and so does `null`.
fn deployer_of(headers: &HeaderMap, body: Sent) -> Result<Option<DeployerBody>, Response> {
    if body.as_ref().is_ok_and(Bytes::is_empty) {
        return Ok(None);
    }
    json_typed(headers)?;
    let asked = json_body::<Option<NewDeployCredentialBody>>(body)?;
    Ok(asked.and_then(|asked| asked.person))
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::{
        DeployCredentialBody, DeployerBody, NewDeployCredentialBody, NewProjectBody, ProjectBody,
        ProviderBody,
    };

    const OPERATION: &str = "external/operation.openapi.json";

    #[test]
    fn its_bodies_match_the_operation_contract() {
        round_trips::<NewProjectBody>(OPERATION, "NewProject");
        round_trips::<ProviderBody>(OPERATION, "TrustedProvider");
        round_trips::<ProjectBody>(OPERATION, "Project");
        round_trips::<DeployCredentialBody>(OPERATION, "DeployCredential");
        round_trips::<NewDeployCredentialBody>(OPERATION, "NewDeployCredential");
        round_trips::<DeployerBody>(OPERATION, "Deployer");
    }
}
