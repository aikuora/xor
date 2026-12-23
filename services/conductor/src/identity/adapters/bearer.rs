//! The platform token every end user's route takes its person from, as `Authorization: Bearer`:
//! its signature and claims are checked as the request arrives, and whether it still counts as
//! part of each work the route opens, before anything else, and of each batch a stream reads; a
//! request with `console`'s cookie is refused, so a browser's cookie never acts for a person on
//! these routes. Every failure answers the same 401, which never says why.

use axum::Json;
use axum::extract::FromRequestParts;
use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use axum::http::request::Parts;
use axum::response::{AppendHeaders, IntoResponse, Response};

use crate::database::{StoreError, Work};
use crate::http::{PlatformError, bearer, cookie, internal};
use crate::ids::{PersonId, ProjectId};
use crate::platform::Platform;

use super::super::application::{ActingError, Caller, EndUser, end_user};
use super::answers::{SESSION_COOKIE, path_project};
use super::tokens::issuing;

/// The challenge of a request without a platform token that counts (RFC 6750, section 3).
const BEARER_CHALLENGE: &str = "Bearer error=\"invalid_token\"";

/// The answer of an end user's route without a platform token that counts, which never says why.
pub fn invalid_token() -> Response {
    (
        StatusCode::UNAUTHORIZED,
        AppendHeaders([(WWW_AUTHENTICATE, BEARER_CHALLENGE)]),
        Json(PlatformError {
            error: "invalid_token".to_owned(),
            reason: None,
        }),
    )
        .into_response()
}

/// A route's work that did not go on as its end user answers the token's 401 once it no longer
/// counts, which never says why.
impl IntoResponse for ActingError {
    fn into_response(self) -> Response {
        match self {
            Self::Stopped => invalid_token(),
            Self::Store(_) => internal(),
        }
    }
}

/// The seconds `user`'s token still counts for, checked again as part of `work`, which sets its
/// project; `None` once it no longer counts.
///
/// # Errors
///
/// When the store fails.
pub async fn token_counts(
    platform: &Platform,
    user: &EndUser,
    work: &mut Work,
) -> Result<Option<u64>, StoreError> {
    user.counts((&platform.identity, &platform.tenancy), work)
        .await
}

/// The end user a request to the project its path names as `project_id` acts for, by the platform
/// token it carries as `Authorization: Bearer`, once its signature and claims check. A request with
/// `console`'s cookie is refused, so a browser's cookie never acts for a person on these routes.
pub struct Bearer(pub Acting);

impl FromRequestParts<Platform> for Bearer {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, platform: &Platform) -> Result<Self, Response> {
        let project = path_project(parts, platform).await?;
        let project = ProjectId::parse(&project).map_err(|_| invalid_token())?;
        if cookie(&parts.headers, SESSION_COOKIE).is_some() {
            return Err(invalid_token());
        }
        let token = bearer(&parts.headers);
        let user = end_user(&platform.signing.keys, issuing(platform), &project, token)
            .ok_or_else(invalid_token)?;
        Ok(Self(Acting {
            platform: platform.clone(),
            user,
        }))
    }
}

/// The end user a request acts for, whose platform token each work of the route checks again on
/// the platform.
pub struct Acting {
    platform: Platform,
    pub user: EndUser,
}

impl Caller for Acting {
    fn project(&self) -> &ProjectId {
        &self.user.project
    }

    fn person(&self) -> &PersonId {
        &self.user.person
    }

    async fn check(&self, work: &mut Work) -> Result<(), ActingError> {
        token_counts(&self.platform, &self.user, work)
            .await?
            .map(drop)
            .ok_or(ActingError::Stopped)
    }
}
