//! The APIs egress serves and their `OpenAPI` documents, built from their routes' own declarations,
//! so a document cannot differ from the code that answers it. The request the call API carries is
//! `protocol`'s, the one `conductor` signs with a run's work, whose header and claims the document
//! gives.

use std::sync::Arc;

use axum::Json;
use axum::extract::{FromRef, Request, State};
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use sha2::{Digest as _, Sha256};
use utoipa::openapi::security::{HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;

use crate::calls::{self, EgressPorts};
use crate::models::{self, ModelPorts};
use crate::oidc::{self, OidcPorts};

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Signed request",
        version = "0.4.0",
        description = "The request conductor signs for each call that opens a credential: a run's call, naming its step and its sequence within the run, signed when the run asks for the call and carried by sandbox to egress and by egress to the record and to vault; a session's model call; and a sign-in's code exchange. It is a compact JWS signed with EdDSA under a key egress and vault know by its RFC 7638 thumbprint, typed `request+jwt`, valid 120 seconds from conductor's clock, and checked with 30 seconds of leeway for the checking unit's clock. Also egress's endpoint that receives a run's call with its request."
    ),
    components(schemas(protocol::RequestHeader, protocol::RequestClaims))
)]
struct SignedRequestDocument;

/// The call API, for `sandbox`: `contracts/internal/signed-request.openapi.json`.
pub fn calls() -> OpenApiRouter<Arc<EgressPorts>> {
    OpenApiRouter::with_openapi(SignedRequestDocument::openapi()).merge(calls::router())
}

/// Declares `conductor`'s key, the outbound requests' bearer credential.
struct ConductorKey;

impl Modify for ConductorKey {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        let key = HttpBuilder::new()
            .scheme(HttpAuthScheme::Bearer)
            .description(Some("The key of conductor's pair with egress."))
            .build();
        components.add_security_scheme("conductor", SecurityScheme::Http(key));
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Outbound requests",
        version = "0.6.0",
        description = "egress's requests to the outside for conductor: a trusted OIDC provider's key set, with its authorization and token endpoints when a project admin may sign in through it, and the exchange of an authorization code with the project's client secret, which egress opens from vault and which never leaves egress, or with a client assertion conductor signed in its place, for which egress asks vault nothing; and a session's model call, recorded through conductor before it leaves, sent with the key vault opens for its provider's name and kind, and answered as the model writes it. Each OIDC provider is reached only at the base URL the operator configured for its issuer, and a key set the operator placed at another origin only at that origin, and each model provider only at its kind's official address or the one the operator set for that kind. Only conductor asks, with the key of its pair with egress. Each code exchange and model call carries the request conductor signed for it, which egress checks before anything else, refusing one whose project, provider, model or issuer differs from the body's."
    ),
    modifiers(&ConductorKey)
)]
struct OutboundDocument;

/// What the outbound requests are served with: the OIDC requests' ports and the model calls'.
#[derive(Clone)]
pub struct Outbound {
    pub oidc: Arc<OidcPorts>,
    pub models: Arc<ModelPorts>,
}

/// `conductor`, the outbound requests' only caller, known by the SHA-256 of the key of its pair
/// with egress, so the key itself is not kept; and the keys of egress's other pairs, which egress
/// sends and no caller of egress does.
pub struct Caller {
    conductor: Vec<u8>,
    others: Vec<Vec<u8>>,
}

impl Caller {
    /// `conductor` known by `key`, apart from `others`; `None` when `key` is one of them, which
    /// could not tell `conductor` from egress's own pairs.
    pub fn new(key: &str, others: &[&str]) -> Option<Self> {
        let conductor = hash(key);
        let others: Vec<Vec<u8>> = others.iter().map(|other| hash(other)).collect();
        (!others.contains(&conductor)).then_some(Self { conductor, others })
    }

    /// Whether `presented` is `conductor`'s key: 401 without one or with a key that is no pair's,
    /// 403 with the key of another of egress's pairs.
    fn admit(&self, presented: Option<&str>) -> Result<(), StatusCode> {
        let presented = hash(presented.ok_or(StatusCode::UNAUTHORIZED)?);
        if presented == self.conductor {
            Ok(())
        } else if self.others.contains(&presented) {
            Err(StatusCode::FORBIDDEN)
        } else {
            Err(StatusCode::UNAUTHORIZED)
        }
    }
}

fn hash(key: &str) -> Vec<u8> {
    Sha256::digest(key.as_bytes()).to_vec()
}

/// Lets an outbound request through only from `conductor`, before any of it is read.
pub async fn admit(State(caller): State<Arc<Caller>>, request: Request, next: Next) -> Response {
    let presented = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    match caller.admit(presented) {
        Ok(()) => next.run(request).await,
        Err(status) => {
            let error = if status == StatusCode::FORBIDDEN {
                "this route answers another caller"
            } else {
                "no key of conductor's"
            };
            let body = protocol::Error {
                error: error.to_owned(),
            };
            (status, Json(body)).into_response()
        }
    }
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
