//! The APIs egress serves and their `OpenAPI` documents, built from their routes' own declarations,
//! so a document cannot differ from the code that answers it. The request the call API carries is
//! `protocol`'s, the one `conductor` issues with a run's work.

use std::sync::Arc;

use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

use crate::calls::{self, EgressPorts};
use crate::oidc::{self, OidcPorts};

#[derive(OpenApi)]
#[openapi(info(
    title = "Signed request",
    version = "0.2.0",
    description = "The request for one exact call, issued by conductor with a run's work, carried by sandbox to egress and by egress to vault. Not signed yet. Also egress's endpoint that receives a run's call with its request."
))]
struct SignedRequestDocument;

/// The call API, for `sandbox`: `contracts/internal/signed-request.openapi.json`.
pub fn calls() -> OpenApiRouter<Arc<EgressPorts>> {
    OpenApiRouter::with_openapi(SignedRequestDocument::openapi()).merge(calls::router())
}

#[derive(OpenApi)]
#[openapi(info(
    title = "Outbound requests",
    version = "0.1.0",
    description = "egress's requests to the outside for conductor: a trusted OIDC provider's authorization endpoint and key set, and the exchange of an authorization code with the project's client secret, which egress opens from vault and which never leaves egress. Each provider is reached only at the base URL the operator configured for its issuer. Not signed yet, so egress does not check who asks."
))]
struct OutboundDocument;

/// The outbound requests API, for `conductor`: `contracts/internal/outbound.openapi.json`.
pub fn outbound() -> OpenApiRouter<Arc<OidcPorts>> {
    OpenApiRouter::with_openapi(OutboundDocument::openapi()).merge(oidc::router())
}

#[cfg(test)]
mod tests;
