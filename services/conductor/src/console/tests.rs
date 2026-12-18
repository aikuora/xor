use std::path::PathBuf;

use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use super::*;

/// A tiny build of `console`: its page and one stylesheet.
fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/console")
}

async fn get_path(router: Router, path: &str) -> Response {
    let request = Request::get(path).body(Body::empty()).unwrap();
    router.oneshot(request).await.unwrap()
}

async fn text(response: Response) -> String {
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn header<'a>(response: &'a Response, name: &str) -> &'a str {
    response.headers()[name].to_str().unwrap()
}

#[tokio::test]
async fn each_projects_console_is_its_page_with_the_strict_headers() {
    let router = router(Files::read(&fixture()).unwrap());
    let page = std::fs::read_to_string(fixture().join(INDEX)).unwrap();
    for path in [
        "/console/0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01/",
        "/console/0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01/invitations/5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94",
        "/console/index.html",
    ] {
        let answer = get_path(router.clone(), path).await;
        assert_eq!(answer.status(), StatusCode::OK, "{path}");
        assert_eq!(header(&answer, "content-security-policy"), POLICY);
        assert_eq!(
            POLICY,
            "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; require-trusted-types-for 'script'; trusted-types 'none'"
        );
        assert_eq!(header(&answer, "x-frame-options"), "DENY");
        assert_eq!(header(&answer, "cross-origin-opener-policy"), "same-origin");
        assert_eq!(header(&answer, "x-content-type-options"), "nosniff");
        assert_eq!(header(&answer, "referrer-policy"), "no-referrer");
        assert_eq!(header(&answer, "content-type"), "text/html; charset=utf-8");
        assert_eq!(text(answer).await, page);
    }
}

#[tokio::test]
async fn its_other_files_are_served_with_their_media_type_and_the_same_headers() {
    let router = router(Files::read(&fixture()).unwrap());
    let answer = get_path(router.clone(), "/console/assets/console.css").await;
    assert_eq!(answer.status(), StatusCode::OK);
    assert_eq!(header(&answer, "content-type"), "text/css; charset=utf-8");
    assert_eq!(header(&answer, "content-security-policy"), POLICY);
    assert_eq!(header(&answer, "x-frame-options"), "DENY");
    assert_eq!(text(answer).await, "body { margin: 0; }\n");
    for missing in [
        "/console/assets/missing.js",
        "/console/not-a-project/",
        "/console/../Cargo.toml",
        "/console/%2e%2e/Cargo.toml",
    ] {
        let answer = get_path(router.clone(), missing).await;
        assert_eq!(answer.status(), StatusCode::NOT_FOUND, "{missing}");
    }
}

#[tokio::test]
async fn without_its_folder_conductor_serves_no_console() {
    let platform =
        crate::platform::without_vault(&sqlx::PgPool::connect_lazy("postgres://x").unwrap());
    let answer = get_path(
        crate::public_api(platform, None),
        "/console/0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01/",
    )
    .await;
    assert_eq!(answer.status(), StatusCode::NOT_FOUND);
}

#[test]
fn a_folder_without_its_page_is_refused_at_start() {
    let assets = fixture().join("assets");
    assert!(matches!(
        Files::read(&assets),
        Err(ConsoleError::NoIndex(_))
    ));
    assert!(matches!(
        Files::read(&fixture().join("missing")),
        Err(ConsoleError::Read(..))
    ));
}

#[test]
fn a_file_is_served_as_what_its_extension_says_or_as_bytes() {
    assert_eq!(media("app.js"), "text/javascript; charset=utf-8");
    assert_eq!(media("fonts/inter.woff2"), "font/woff2");
    assert_eq!(media("README"), BYTES);
    assert_eq!(media("archive.tar.gz"), BYTES);
}
