//! The API egress serves and its `OpenAPI` document, built from its route's own declaration, so the
//! document cannot differ from the code that answers it. The request it carries is `protocol`'s,
//! the one `conductor` issues with a run's work.

use std::sync::Arc;

use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

use crate::calls::{self, EgressPorts};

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

#[cfg(test)]
mod tests;
