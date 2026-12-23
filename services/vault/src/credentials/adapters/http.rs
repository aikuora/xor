//! The credential routes: `conductor` stores and deletes one sealed credential per request, and
//! `egress` opens the one credential a call, a code exchange or a model call needs, with the
//! request `conductor` signed for it, which alone names the credential.

use axum::Json;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use protocol::{
    Credential, CredentialRequest, Error, Purpose, RequestClaims, RequestPurpose, SEALED_MAX_BYTES,
    Sealed,
};
use serde::Deserialize;
use utoipa::IntoParams;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::callers::Caller;
use crate::http::{admit, error, internal, json, read, too_large};
use crate::ids::ProjectId;
use crate::vault::Vault;

use super::super::application::{
    StoreRefusal, Unopened, delete_sealed, open_credential, store_sealed,
};
use super::super::domain::{Entry, NotSealed, Spending, Wanted};
use super::super::ports::Stored;

/// The largest request to open a credential vault reads: the longest signed request, and room for
/// the object around it.
const REQUEST_LIMIT_BYTES: usize = protocol::SIGNED_REQUEST_MAX_CHARS + 1024;

/// One answer for every request vault does not open with, so a caller learns nothing of which
/// check it failed.
const REFUSED_REQUEST: &str = "refused: not a request conductor signed, within its time, used once";

pub fn router() -> OpenApiRouter<Vault> {
    let sealed = OpenApiRouter::new()
        .routes(routes!(store_handler, delete_handler))
        .layer(DefaultBodyLimit::max(SEALED_MAX_BYTES));
    let opening = OpenApiRouter::new()
        .routes(routes!(open_handler))
        .layer(DefaultBodyLimit::max(REQUEST_LIMIT_BYTES));
    sealed.merge(opening)
}

/// The entry a sealed credential's path names, read as text so that vault, not the router, answers
/// a value that is not valid.
#[derive(Deserialize, IntoParams)]
#[into_params(parameter_in = Path)]
struct EntryPath {
    /// The project.
    #[param(format = "uuid")]
    project: String,
    /// What the credential is for.
    #[param(inline, value_type = Purpose)]
    purpose: String,
    /// The connector's name, the OIDC provider's issuer, or the declared model provider's name,
    /// percent-encoded.
    name: String,
}

/// The project and the entry of a request `conductor` sent, or the answer that refuses it.
async fn conductors(
    vault: &Vault,
    headers: &HeaderMap,
    path: &EntryPath,
) -> Result<(ProjectId, Entry), Response> {
    admit(vault, headers, Caller::Conductor).await?;
    let refuse = |what: &str| error(StatusCode::BAD_REQUEST, format!("the {what} is not valid"));
    let project = ProjectId::parse(&path.project).ok_or_else(|| refuse("project"))?;
    let purpose = Purpose::parse(&path.purpose).ok_or_else(|| refuse("purpose"))?;
    let entry = Entry::new(purpose, &path.name).ok_or_else(|| refuse("name"))?;
    Ok((project, entry))
}

fn refused(refusal: &StoreRefusal) -> Response {
    match refusal {
        StoreRefusal::NotSealed(NotSealed::TooLarge) => too_large(),
        StoreRefusal::NotSealed(not) => error(StatusCode::BAD_REQUEST, not.to_string()),
        StoreRefusal::NotOpened => error(StatusCode::UNPROCESSABLE_ENTITY, refusal.to_string()),
        StoreRefusal::Spent => error(StatusCode::CONFLICT, refusal.to_string()),
        StoreRefusal::Failed(_) => internal(),
    }
}

/// Stores one sealed credential as the entry, once it opens with the `info` of this project,
/// purpose, name, the model provider's kind it names and its own ticket, for the project's current
/// key; only its sealed bytes are kept. A model key names its provider's kind, and replaces
/// whatever key the name held, of any kind.
#[utoipa::path(
    put,
    path = "/v1/projects/{project}/credentials/{purpose}/{name}",
    operation_id = "storeSealedCredential",
    security(("conductor" = [])),
    params(EntryPath),
    request_body(content = inline(Sealed), description = "One sealed credential, of at most 4 KiB."),
    responses(
        (status = 201, description = "Stored; the entry had no credential."),
        (status = 204, description = "Stored in place of the entry's credential."),
        (status = 400, description = "Not one sealed credential of the format, a model key without its provider's kind or another credential with one, or a project, purpose or name that is not valid.", body = Error),
        (status = 401, description = "No known service key.", body = Error),
        (status = 403, description = "The service key is not conductor's.", body = Error),
        (status = 409, description = "Its ticket was already spent.", body = Error),
        (status = 413, description = "Over 4 KiB.", body = Error),
        (status = 422, description = "It does not open as this entry of this project with the project's current key.", body = Error),
        (status = 500, description = "The key service or the database failed.", body = Error),
    ),
)]
async fn store_handler(
    State(vault): State<Vault>,
    headers: HeaderMap,
    Path(path): Path<EntryPath>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let (project, entry) = match conductors(&vault, &headers, &path).await {
        Ok(found) => found,
        Err(refusal) => return refusal,
    };
    let body = match read(body) {
        Ok(body) => body,
        Err(refusal) => return refusal,
    };
    match store_sealed(&vault.sealed, &vault.keys, &project, &entry, &body).await {
        Ok(Stored::Created) => StatusCode::CREATED.into_response(),
        Ok(Stored::Replaced) => StatusCode::NO_CONTENT.into_response(),
        Err(refusal) => refused(&refusal),
    }
}

/// Deletes the entry's sealed credential; its ticket stays spent.
#[utoipa::path(
    delete,
    path = "/v1/projects/{project}/credentials/{purpose}/{name}",
    operation_id = "deleteSealedCredential",
    security(("conductor" = [])),
    params(EntryPath),
    responses(
        (status = 204, description = "Deleted."),
        (status = 400, description = "A project, purpose or name that is not valid.", body = Error),
        (status = 401, description = "No known service key.", body = Error),
        (status = 403, description = "The service key is not conductor's.", body = Error),
        (status = 404, description = "The entry has no sealed credential.", body = Error),
        (status = 500, description = "The database failed.", body = Error),
    ),
)]
async fn delete_handler(
    State(vault): State<Vault>,
    headers: HeaderMap,
    Path(path): Path<EntryPath>,
) -> Response {
    let (project, entry) = match conductors(&vault, &headers, &path).await {
        Ok(found) => found,
        Err(refusal) => return refusal,
    };
    match delete_sealed(&vault.sealed, &project, &entry).await {
        Ok(true) => StatusCode::NO_CONTENT.into_response(),
        Ok(false) => error(StatusCode::NOT_FOUND, "the entry has no sealed credential"),
        Err(_) => internal(),
    }
}

/// The project, the credential and the request to spend that a checked request's claims name, the
/// only place an opening learns them from.
fn requested(claims: &RequestClaims) -> Option<(ProjectId, Wanted, Spending)> {
    let (purpose, name, kind) = match &claims.purpose {
        RequestPurpose::Connector(call) => (Purpose::Connector, &call.connector, None),
        RequestPurpose::OidcClient(oidc) => (Purpose::OidcClient, &oidc.issuer, None),
        RequestPurpose::Model(model) => (
            Purpose::Model,
            &model.provider.name,
            Some(model.provider.kind),
        ),
    };
    let wanted = Wanted::new(Entry::new(purpose, name)?, kind)?;
    let spending = Spending::new(&claims.jti, claims.exp)?;
    Some((ProjectId::parse(&claims.project_id)?, wanted, spending))
}

/// Gives one credential, once for each request `conductor` signed, whose claims alone name it: a
/// connector's, for one exact call, a project's OIDC client secret, or a declared model provider's
/// key, only if it was sealed for the kind asked.
#[utoipa::path(
    post,
    path = "/v1/credentials",
    operation_id = "openCredential",
    security(("egress" = [])),
    request_body = CredentialRequest,
    responses(
        (status = 200, description = "The credential.", body = Credential),
        (status = 400, description = "Not one request of the contract, or a signed request naming a project or a name that is not valid.", body = Error),
        (status = 401, description = "No known service key.", body = Error),
        (status = 403, description = "The service key is not egress's, or the request is not one conductor signed with a key vault knows, within its time, or was already used to open a credential.", body = Error),
        (status = 404, description = "The entry has no credential, or a model key sealed for another kind.", body = Error),
        (status = 413, description = "Over 194 KiB.", body = Error),
        (status = 500, description = "The key service or the database failed.", body = Error),
    ),
)]
async fn open_handler(
    State(vault): State<Vault>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    if let Err(refusal) = admit(&vault, &headers, Caller::Egress).await {
        return refusal;
    }
    let request: CredentialRequest = match json(body) {
        Ok(request) => request,
        Err(refusal) => return refusal,
    };
    let now = protocol::unix_now();
    let Ok(claims) = vault.requests.check_any(&request.request, now) else {
        return error(StatusCode::FORBIDDEN, REFUSED_REQUEST);
    };
    let Some((project, wanted, spending)) = requested(&claims) else {
        return error(
            StatusCode::BAD_REQUEST,
            "the project or the name is not valid",
        );
    };
    let opened = open_credential(
        &vault.sealed,
        &vault.keys,
        (&project, &wanted),
        (&spending, now),
    );
    match opened.await {
        Ok(Some(credential)) => Json(Credential {
            secret: credential.reveal().to_owned(),
        })
        .into_response(),
        Ok(None) => error(StatusCode::NOT_FOUND, "the entry has no credential"),
        Err(Unopened::Spent) => error(StatusCode::FORBIDDEN, REFUSED_REQUEST),
        Err(Unopened::Failed(_)) => internal(),
    }
}
