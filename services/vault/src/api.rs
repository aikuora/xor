//! The API vault serves and its `OpenAPI` document, built from its routes' own declarations, so the
//! document cannot differ from the code that answers it.

use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;

use crate::vault::Vault;
use crate::{credentials, keys};

/// Declares each caller's service key, sent as its bearer credential, by the name the document's
/// operations give it in their `security`, with what the key lets its caller do.
struct ServiceKeys;

const CALLERS: [(&str, &str); 2] = [
    (
        "conductor",
        "conductor's service key: it reads keys, and stores and deletes sealed credentials.",
    ),
    ("egress", "egress's service key: it opens credentials."),
];

impl Modify for ServiceKeys {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        for (caller, description) in CALLERS {
            let key = HttpBuilder::new()
                .scheme(HttpAuthScheme::Bearer)
                .description(Some(description))
                .build();
            components.add_security_scheme(caller, SecurityScheme::Http(key));
        }
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Credential",
        version = "0.6.0",
        description = "vault gives conductor each project's public key and stores the credentials sealed for it, one per request, and opens one credential for egress, only with a request conductor signed, whose claims alone name the credential, and only once for each request. Each route answers only its own caller, known by its service key."
    ),
    modifiers(&ServiceKeys)
)]
struct CredentialDocument;

/// The credential API, for `conductor` and `egress`: `contracts/internal/credential.openapi.json`.
pub fn credential() -> OpenApiRouter<Vault> {
    OpenApiRouter::with_openapi(CredentialDocument::openapi())
        .merge(keys::router())
        .merge(credentials::router())
}

#[cfg(test)]
mod tests;
