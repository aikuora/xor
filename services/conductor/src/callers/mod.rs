//! Callers: who asks conductor's internal APIs, so each route answers only its own caller:
//! `sandbox`'s main process and `egress`, each by the key of its pair with conductor, and each
//! project's process by its project's own key, worthless on any other project's routes. Its public
//! interface is what this file re-exports.

mod adapters;
mod domain;

pub use adapters::http::admit;
pub use domain::Callers;

#[cfg(test)]
mod tests;

#[cfg(test)]
pub mod testing {
    //! The callers' keys every test serves conductor with, and the key each internal route takes.

    use axum::Router;
    use axum::extract::Request;
    use axum::http::HeaderValue;
    use axum::http::header::AUTHORIZATION;
    use axum::middleware;
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use hmac::{Hmac, KeyInit as _, Mac as _};
    use sha2::Sha256;

    use super::Callers;
    use super::domain::Expected;

    /// The key of `sandbox`'s pair with conductor in tests.
    pub const SANDBOX_KEY: &str = "sandbox-work-key";
    /// The key of `egress`'s pair with conductor in tests.
    pub const EGRESS_KEY: &str = "egress-record-key";

    pub fn callers() -> Callers {
        Callers::new(SANDBOX_KEY, EGRESS_KEY).unwrap()
    }

    /// `project`'s own key, as `sandbox` derives and sends it.
    pub fn project_key(project: &str) -> String {
        let mac = Hmac::<Sha256>::new_from_slice(SANDBOX_KEY.as_bytes()).unwrap();
        URL_SAFE_NO_PAD.encode(mac.chain_update(project.as_bytes()).finalize().into_bytes())
    }

    /// The key the internal route at `path` takes from its own caller; `None` for any other path.
    pub fn key_for(path: &str) -> Option<String> {
        let path = path.split('?').next().unwrap_or_default();
        match Expected::of(path)? {
            Expected::Sandbox => Some(SANDBOX_KEY.to_owned()),
            Expected::Egress => Some(EGRESS_KEY.to_owned()),
            Expected::Project(project) => Some(project_key(project)),
        }
    }

    /// `internal` asked as each route's own caller would ask it: a request that names no key of
    /// its own carries the one its route takes.
    pub fn keyed(internal: Router) -> Router {
        internal.layer(middleware::map_request(|mut request: Request| async move {
            let key = key_for(request.uri().path());
            if let (false, Some(key)) = (request.headers().contains_key(AUTHORIZATION), key) {
                let value = HeaderValue::from_str(&format!("Bearer {key}")).unwrap();
                request.headers_mut().insert(AUTHORIZATION, value);
            }
            request
        }))
    }
}
