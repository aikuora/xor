//! The internal listener's door: every request reaches its route only from that route's caller,
//! before any of it is read.

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::Next;
use axum::response::Response;

use crate::http::{bearer, error};
use crate::platform::Platform;

use super::super::domain::{Expected, Refusal};

/// Lets a request through only from the caller its route answers: anyone without a key, or with
/// one that is no caller's and not of a project key's form, gets 401, another caller 403.
pub async fn admit(State(platform): State<Platform>, request: Request, next: Next) -> Response {
    let expected = Expected::of(request.uri().path());
    let presented = bearer(request.headers());
    match expected.map(|expected| platform.callers.admit(presented, expected)) {
        Some(Ok(())) => next.run(request).await,
        Some(Err(Refusal::Other)) => {
            error(StatusCode::FORBIDDEN, "this route answers another caller")
        }
        Some(Err(Refusal::Unknown)) | None => {
            error(StatusCode::UNAUTHORIZED, "no known caller's key")
        }
    }
}
