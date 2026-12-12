use axum::Router;
use axum::routing::post;
use tokio::net::TcpListener;

use super::*;

/// A server on a free local port that answers every `POST /answer` with `size` bytes.
async fn server(size: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route("/answer", post(move || async move { "x".repeat(size) }));
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

#[test]
fn refuses_an_address_the_operator_did_not_configure() {
    let client = InternalClient::new("http://conductor:8081/internal").unwrap();
    for path in [
        "http://elsewhere:8081/internal/v1",
        "//elsewhere/internal/v1",
        "https://conductor:8081/internal/v1",
        "/v1/outside",
        "/internalx/v1",
        "/internal/../v1",
        "internal/v1",
    ] {
        assert!(
            matches!(client.url(path), Err(ClientError::OtherAddress(_))),
            "{path}"
        );
    }
    let url = client.url("/internal/v1/records").unwrap();
    assert_eq!(url.as_str(), "http://conductor:8081/internal/v1/records");
}

#[test]
fn refuses_a_base_that_is_not_http() {
    for base in [
        "file:///etc",
        "conductor:8081",
        "unix:/run/socket",
        "not a url",
    ] {
        assert!(InternalClient::new(base).is_err(), "{base}");
    }
}

#[tokio::test]
async fn sends_nothing_to_another_address() {
    let client = InternalClient::new("http://127.0.0.1:9").unwrap();
    let outcome = client.post_json("http://127.0.0.1:1/x", &"hello").await;
    assert!(matches!(outcome, Err(ClientError::OtherAddress(_))));
}

#[tokio::test]
async fn reads_an_answer_within_its_limit() {
    let client = InternalClient::new(&server(1024).await)
        .unwrap()
        .with_answer_limit(1024);
    let answer = client.post_json("/answer", &"hello").await.unwrap();
    assert_eq!((answer.status, answer.body.len()), (200, 1024));
}

#[tokio::test]
async fn refuses_an_answer_over_its_limit() {
    let client = InternalClient::new(&server(1025).await)
        .unwrap()
        .with_answer_limit(1024);
    let outcome = client.post_json("/answer", &"hello").await;
    assert!(
        matches!(outcome, Err(ClientError::TooLarge(1024))),
        "{outcome:?}"
    );
}
