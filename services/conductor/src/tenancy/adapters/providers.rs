//! The operation API's routes for each trusted provider's client secret: the project's key and a
//! ticket to seal it, then the sealed secret, stored once in `vault` and never replaced.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use protocol::Sealed;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::http::{PlatformError, bearer};
use crate::ids::ProjectId;
use crate::platform::Platform;

use super::super::application::{SealedSecret, TenancyError, sealing, store_client_secret};
use super::http::refusal;

/// The provider whose client secret is about to be sealed.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = SealingRequest, examples(json!({"issuer": "https://accounts.acme.example"})))]
pub struct SealingRequestBody {
    #[schema(min_length = 1, max_length = 255)]
    pub issuer: String,
}

/// The project's public key to seal a provider's client secret for, its id, and the one-use ticket to seal it with, which replaces any earlier ticket of that provider.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[schema(as = Sealing, examples(json!({
    "key": "00000000-0000-4000-8000-000000000001",
    "public_key": "Hq0b6M6eN0UOm3S5Gm5xP3yE0y3Q4bFq9mZ8wK1c2Dk",
    "ticket": "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b"
})))]
pub struct SealingBody {
    #[schema(format = "uuid")]
    pub key: String,
    /// The X25519 public key: 32 bytes, unpadded base64url.
    #[schema(pattern = "^[A-Za-z0-9_-]{43}$")]
    pub public_key: String,
    #[schema(format = "uuid")]
    pub ticket: String,
}

/// A provider's client secret, sealed for the project's key with the provider's ticket.
#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = ClientSecret, examples(json!({
    "issuer": "https://accounts.acme.example",
    "sealed": {
        "format": 1,
        "key": "00000000-0000-4000-8000-000000000001",
        "ticket": "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b",
        "enc": "ZIScMTQ3ByCSFmZU51a5DQMpelsVPXzP9nAVK3zW6ts",
        "ciphertext": "36_qrdYi1t-s3hkVQmXJw8WBR5e28Ac4KcVDkkk-Mlzmug"
    }
})))]
pub struct ClientSecretBody {
    #[schema(min_length = 1, max_length = 255)]
    pub issuer: String,
    #[schema(inline)]
    pub sealed: Sealed,
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(sealing_handler))
        .routes(routes!(client_secret_handler))
}

/// Answers the project's key and a fresh ticket to seal one provider's client secret, while that secret is not stored.
#[utoipa::path(
    post,
    path = "/v1/projects/{project}/providers/sealing",
    operation_id = "sealProviderSecret",
    security(("operator" = [])),
    params(("project" = String, Path, format = "uuid")),
    request_body = SealingRequestBody,
    responses(
        (status = 200, description = "The key and a ticket for that provider's secret.", body = SealingBody),
        (status = 400, description = "The issuer is not valid.", body = PlatformError),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 404, description = "No such project of this operator, or it does not trust that provider.", body = PlatformError),
        (status = 409, description = "That provider's client secret is stored, and is never replaced.", body = PlatformError),
        (status = 502, description = "The credential store failed.", body = PlatformError),
    ),
)]
async fn sealing_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(body): Json<SealingRequestBody>,
) -> Response {
    let secret = bearer(&headers).unwrap_or_default();
    let Ok(project) = ProjectId::parse(&project) else {
        return refusal(&TenancyError::NotFound);
    };
    let vault = &platform.vault;
    match sealing(&platform.tenancy, vault, secret, &project, &body.issuer).await {
        Ok(sealing) => Json(SealingBody {
            key: sealing.key.key,
            public_key: sealing.key.public_key,
            ticket: sealing.ticket,
        })
        .into_response(),
        Err(error) => refusal(&error),
    }
}

/// Stores one provider's sealed client secret in the credential store, unopened, only while that provider has none stored and only with the ticket issued for it, accepted once.
#[utoipa::path(
    put,
    path = "/v1/projects/{project}/providers/client-secret",
    operation_id = "storeProviderSecret",
    security(("operator" = [])),
    params(("project" = String, Path, format = "uuid")),
    request_body = ClientSecretBody,
    responses(
        (status = 201, description = "Stored; it is never replaced."),
        (status = 400, description = "The issuer is not valid, or the sealed secret is not of the format.", body = PlatformError),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 404, description = "No such project of this operator, or it does not trust that provider.", body = PlatformError),
        (status = 409, description = "That provider's client secret is stored, or the ticket is not the one issued for it, or was already used.", body = PlatformError),
        (status = 413, description = "The sealed secret is over 4 KiB.", body = PlatformError),
        (status = 422, description = "The sealed secret does not open as that provider's of this project with the project's key.", body = PlatformError),
        (status = 502, description = "The credential store failed.", body = PlatformError),
    ),
)]
async fn client_secret_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path(project): Path<String>,
    Json(body): Json<ClientSecretBody>,
) -> Response {
    let secret = bearer(&headers).unwrap_or_default();
    let Ok(project) = ProjectId::parse(&project) else {
        return refusal(&TenancyError::NotFound);
    };
    let sealed = SealedSecret {
        issuer: body.issuer,
        sealed: body.sealed,
    };
    let vault = &platform.vault;
    match store_client_secret(&platform.tenancy, vault, secret, &project, &sealed).await {
        Ok(()) => StatusCode::CREATED.into_response(),
        Err(error) => refusal(&error),
    }
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::{ClientSecretBody, SealingBody, SealingRequestBody};

    const OPERATION: &str = "external/operation.openapi.json";

    #[test]
    fn its_bodies_match_the_operation_contract() {
        round_trips::<SealingRequestBody>(OPERATION, "SealingRequest");
        round_trips::<SealingBody>(OPERATION, "Sealing");
        round_trips::<ClientSecretBody>(OPERATION, "ClientSecret");
    }
}
