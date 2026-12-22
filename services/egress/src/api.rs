//! The APIs egress serves and their `OpenAPI` documents, built from their routes' own declarations,
//! so a document cannot differ from the code that answers it. The request the call API carries is
//! `protocol`'s, the one `conductor` issues with a run's work.

use std::sync::Arc;

use axum::extract::FromRef;
use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

use crate::calls::{self, EgressPorts};
use crate::models::{self, ModelPorts};
use crate::oidc::{self, OidcPorts};

#[derive(OpenApi)]
#[openapi(info(
    title = "Signed request",
    version = "0.3.0",
    description = "The request for one exact call of a run, naming its sequence within the run, issued by conductor when the run asks for the call, carried by sandbox to egress and by egress to the record and to vault. Not signed yet. Also egress's endpoint that receives a run's call with its request."
))]
struct SignedRequestDocument;

/// The call API, for `sandbox`: `contracts/internal/signed-request.openapi.json`.
pub fn calls() -> OpenApiRouter<Arc<EgressPorts>> {
    OpenApiRouter::with_openapi(SignedRequestDocument::openapi()).merge(calls::router())
}

#[derive(OpenApi)]
#[openapi(info(
    title = "Outbound requests",
    version = "0.3.0",
    description = "egress's requests to the outside for conductor: a trusted OIDC provider's key set, with its authorization endpoint when a project admin may sign in through it, and the exchange of an authorization code with the project's client secret, which egress opens from vault and which never leaves egress; and a session's model call, recorded through conductor before it leaves, sent with the key vault opens for its provider's name and kind, and answered as the model writes it. Each OIDC provider is reached only at the base URL the operator configured for its issuer, and a key set the operator placed at another origin only at that origin, and each model provider only at its kind's official address or the one the operator set for that kind. Not signed yet, so egress does not check who asks."
))]
struct OutboundDocument;

/// What the outbound requests are served with: the OIDC requests' ports and the model calls'.
#[derive(Clone)]
pub struct Outbound {
    pub oidc: Arc<OidcPorts>,
    pub models: Arc<ModelPorts>,
}

impl FromRef<Outbound> for Arc<OidcPorts> {
    fn from_ref(outbound: &Outbound) -> Self {
        Arc::clone(&outbound.oidc)
    }
}

impl FromRef<Outbound> for Arc<ModelPorts> {
    fn from_ref(outbound: &Outbound) -> Self {
        Arc::clone(&outbound.models)
    }
}

/// The outbound requests API, for `conductor`: `contracts/internal/outbound.openapi.json`.
pub fn outbound() -> OpenApiRouter<Outbound> {
    OpenApiRouter::with_openapi(OutboundDocument::openapi())
        .merge(oidc::router())
        .merge(models::router())
}

#[cfg(test)]
mod tests;
