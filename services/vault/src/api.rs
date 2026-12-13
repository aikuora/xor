//! The API vault serves and its `OpenAPI` document, built from its route's own declaration, so the
//! document cannot differ from the code that answers it.

use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

use crate::credentials::{self, ConfiguredCredentials};

#[derive(OpenApi)]
#[openapi(info(
    title = "Credential",
    version = "0.2.0",
    description = "vault opens the one credential a request's connector needs, for egress."
))]
struct CredentialDocument;

/// The credential API, for `egress`: `contracts/internal/credential.openapi.json`.
pub fn credential() -> OpenApiRouter<ConfiguredCredentials> {
    OpenApiRouter::with_openapi(CredentialDocument::openapi()).merge(credentials::router())
}

#[cfg(test)]
mod tests;
