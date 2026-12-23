//! Calls across origins: only an origin a registered governance client calls from gets a
//! cross-origin answer, and only from the governance routes, never with credentials; a cross-site
//! request a page sends without asking first carries no credential, and is refused.

use axum::body::Body;
use axum::http::{HeaderMap, Request};
use serde_json::json;
use tower::ServiceExt;

use crate::platform::testing::ORIGIN;

use super::clients::{GOVERNOR, SIGN_OUT, TOKEN, WEB};
use super::governed::{ACTS, ADMIN};
use super::{Call, Platformed, platformed};

/// The origin the browser's client calls from, as the tests register it.
const WEB_ORIGIN: &str = "https://admin.acme.example";

/// The names of an answer's `Access-Control-*` headers.
fn cross_origin_headers(headers: &HeaderMap) -> Vec<&str> {
    headers
        .keys()
        .map(axum::http::HeaderName::as_str)
        .filter(|name| name.starts_with("access-control-"))
        .collect()
}

/// The header `name` of `headers`, as text.
fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).map(|value| value.to_str().unwrap())
}

impl Platformed {
    /// The status and headers of a browser's preflight from `origin`, before a `method` call of
    /// `path` with an `Authorization` header and a JSON body.
    async fn preflight(&self, path: &str, origin: &str, method: &str) -> (u16, HeaderMap) {
        let path = path
            .replace("{project_id}", &self.project)
            .replace("{project}", &self.project);
        let request = Request::builder()
            .method("OPTIONS")
            .uri(path)
            .header("origin", origin)
            .header("access-control-request-method", method)
            .header(
                "access-control-request-headers",
                "authorization, content-type",
            )
            .body(Body::empty())
            .unwrap();
        let answer = self.router.clone().oneshot(request).await.unwrap();
        (answer.status().as_u16(), answer.headers().clone())
    }
}

/// That a preflight's answer allows `WEB_ORIGIN` what a governance client's page sends, and no
/// credentials.
fn allows_the_client(path: &str, (status, headers): (u16, HeaderMap)) {
    assert_eq!(status, 204, "{path}");
    assert_eq!(
        header(&headers, "access-control-allow-origin"),
        Some(WEB_ORIGIN)
    );
    assert_eq!(
        header(&headers, "access-control-allow-methods"),
        Some("GET, POST")
    );
    assert_eq!(
        header(&headers, "access-control-allow-headers"),
        Some("authorization, content-type")
    );
    assert_eq!(header(&headers, "access-control-max-age"), Some("600"));
    assert_eq!(header(&headers, "vary"), Some("origin"));
    assert_eq!(header(&headers, "access-control-allow-credentials"), None);
}

#[tokio::test]
async fn a_cross_origin_call_from_an_origin_no_client_has_gets_no_cross_origin_answer_in_postgres()
{
    let platform = platformed().await;
    for (path, method) in [
        (GOVERNOR, "GET"),
        (TOKEN, "POST"),
        (SIGN_OUT, "POST"),
        (ACTS, "POST"),
    ] {
        allows_the_client(path, platform.preflight(path, WEB_ORIGIN, method).await);
    }
    let unregistered = [
        "https://evil.example",
        "https://admin.acme.example.evil.example",
        "http://admin.acme.example",
        "https://admin.acme.example:8443",
        "https://ADMIN.acme.example",
        "null",
        ORIGIN,
    ];
    for origin in unregistered {
        let (status, headers) = platform.preflight(GOVERNOR, origin, "GET").await;
        assert_ne!(status, 204, "{origin}");
        assert!(cross_origin_headers(&headers).is_empty(), "{origin}");
    }
    // Only the governance routes answer across origins.
    for path in [
        "/v1/projects/{project_id}/token",
        "/v1/projects/{project_id}/sessions",
        "/v1/token/keys",
        "/v1/projects",
        "/v1/projects/{project}/versions",
    ] {
        let (status, headers) = platform.preflight(path, WEB_ORIGIN, "POST").await;
        assert_ne!(status, 204, "{path}");
        assert!(cross_origin_headers(&headers).is_empty(), "{path}");
    }
}

#[tokio::test]
async fn only_a_registered_origin_may_read_a_governance_answer_and_never_with_credentials_in_postgres()
 {
    let platform = platformed().await;
    platform.admin(ADMIN).await;
    let token = platform.governance_token(WEB, ADMIN).await;
    for (origin, allowed) in [
        (WEB_ORIGIN, Some(WEB_ORIGIN)),
        ("https://evil.example", None),
    ] {
        let mut call = Call::new("GET", GOVERNOR, &[&platform.project]).with_token(&token);
        call.origin = Some(origin);
        let answer = platform.send(call).await;
        assert_eq!(answer.status, 200, "{origin}");
        assert_eq!(
            header(&answer.headers, "access-control-allow-origin"),
            allowed
        );
        assert_eq!(
            header(&answer.headers, "access-control-allow-credentials"),
            None
        );
        assert_eq!(header(&answer.headers, "vary"), Some("origin"));
        let mut keys = Call::new("GET", "/v1/token/keys", &[]);
        keys.origin = Some(origin);
        let answer = platform.send(keys).await;
        assert!(cross_origin_headers(&answer.headers).is_empty(), "{origin}");
    }
}

#[tokio::test]
async fn a_cross_site_request_carries_no_credential_and_is_refused_in_postgres() {
    let platform = platformed().await;
    let session = platform.admin(ADMIN).await;
    let token = platform.governance_token(WEB, ADMIN).await;
    let asked = json!({"kind": "enter_credential", "connector": "notes"}).to_string();
    // What a page sends without asking first: a form, from its own origin, with no
    // `Authorization` header, which only a preflight could add.
    let sent = |origin: &'static str, content_type: &'static str, cookie: Option<String>| {
        let mut call = Call::new("POST", ACTS, &[&platform.project]).with_cookie(cookie);
        call.origin = Some(origin);
        call.content_type = Some(content_type);
        call.body = Some(asked.clone());
        call
    };
    for content_type in ["text/plain", "application/x-www-form-urlencoded"] {
        // Without a token, only a request from the platform's own origin is read any further.
        let bare = sent("https://evil.example", content_type, None);
        assert_eq!(platform.send(bare).await.status, 403, "{content_type}");
        // A browser sends the session's cookie, `SameSite=Strict`, to no other site; a page of a
        // site's other origin that it reaches anyway is still refused.
        for origin in ["https://evil.example", WEB_ORIGIN] {
            let with_cookie = sent(origin, content_type, Some(session.clone()));
            assert_eq!(platform.send(with_cookie).await.status, 403, "{origin}");
        }
    }
    // Even a registered client's own page sends its session's cookie nowhere: its preflight
    // allows no credentials, and its JSON from that origin is refused with one.
    let (_, preflight) = platform.preflight(ACTS, WEB_ORIGIN, "POST").await;
    assert_eq!(header(&preflight, "access-control-allow-credentials"), None);
    let mut with_cookie = Call::new("POST", ACTS, &[&platform.project])
        .json(&json!({"kind": "enter_credential", "connector": "notes"}))
        .with_cookie(Some(session));
    with_cookie.origin = Some(WEB_ORIGIN);
    assert_eq!(platform.send(with_cookie).await.status, 403);
    // A token comes only with JSON, which needs a preflight first.
    let mut form = sent(WEB_ORIGIN, "text/plain", None).with_token(&token);
    form.origin = Some(WEB_ORIGIN);
    assert_eq!(platform.send(form).await.status, 415);
}
