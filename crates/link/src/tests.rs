use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::http::{HeaderMap, StatusCode, header};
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
    let client = Link::new("http://conductor:8081/internal").unwrap();
    for path in [
        "http://elsewhere:8081/internal/v1",
        "//elsewhere/internal/v1",
        "https://conductor:8081/internal/v1",
        "/v1/outside",
        "/internalx/v1",
        "/internal/../v1",
        "/internal/%2e%2e/v1",
        "/internal/.%2E/v1",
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
        assert!(Link::new(base).is_err(), "{base}");
    }
}

#[tokio::test]
async fn sends_nothing_to_another_address() {
    let client = Link::new("http://127.0.0.1:9").unwrap();
    let outcome = client.post_json("http://127.0.0.1:1/x", &"hello").await;
    assert!(matches!(outcome, Err(ClientError::OtherAddress(_))));
}

#[tokio::test]
async fn reads_an_answer_within_its_limit() {
    let client = Link::new(&server(1024).await)
        .unwrap()
        .with_answer_limit(1024);
    let answer = client.post_json("/answer", &"hello").await.unwrap();
    assert_eq!((answer.status, answer.body.len()), (200, 1024));
}

#[tokio::test]
async fn refuses_an_answer_over_its_limit() {
    let client = Link::new(&server(1025).await)
        .unwrap()
        .with_answer_limit(1024);
    let outcome = client.post_json("/answer", &"hello").await;
    assert!(
        matches!(outcome, Err(ClientError::TooLarge(1024))),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn follows_no_redirect() {
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&hits);
    let elsewhere = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = format!("http://{}/taken", elsewhere.local_addr().unwrap());
    let app = Router::new().route(
        "/taken",
        post(move || async move {
            counted.fetch_add(1, Ordering::SeqCst);
        }),
    );
    tokio::spawn(async move { axum::serve(elsewhere, app).await });
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let redirect = Router::new().route(
        "/answer",
        post(move || async move { (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, target)]) }),
    );
    tokio::spawn(async move { axum::serve(listener, redirect).await });
    let answer = Link::new(&base)
        .unwrap()
        .post_json("/answer", &"hello")
        .await
        .unwrap();
    assert_eq!(answer.status, 307);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

/// A server on a free local port that answers every `POST /token` with what it received: its
/// content type, its authorization and its body, one per line.
async fn echo() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route(
        "/token",
        post(|headers: HeaderMap, body: String| async move {
            let header = |name| {
                headers
                    .get(name)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("none")
                    .to_owned()
            };
            format!(
                "{}\n{}\n{body}",
                header(header::CONTENT_TYPE),
                header(header::AUTHORIZATION)
            )
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

#[tokio::test]
async fn posts_a_form_with_basic_authorization() {
    let client = Link::new(&echo().await).unwrap();
    let basic = Basic {
        user: "client",
        password: "s3cret", // betterleaks:allow -- this test's made-up client secret
    };
    let fields = [("grant_type", "authorization_code"), ("code", "a b&c=d")];
    let answer = client
        .post_form("/token", &fields, Some(basic))
        .await
        .unwrap();
    assert_eq!(
        String::from_utf8(answer.body).unwrap(),
        "application/x-www-form-urlencoded\nBasic Y2xpZW50OnMzY3JldA==\ngrant_type=authorization_code&code=a+b%26c%3Dd"
    );
}

#[tokio::test]
async fn form_encodes_the_basic_pair_before_it_is_sent() {
    let client = Link::new(&echo().await).unwrap();
    let basic = Basic {
        user: "xor console",
        password: "s3cr3t/with+odd&chars=~é", // betterleaks:allow -- this test's made-up client secret
    };
    let answer = client
        .post_form("/token", &[("code", "c")], Some(basic))
        .await
        .unwrap();
    // The base64 of `xor+console:s3cr3t%2Fwith%2Bodd%26chars%3D%7E%C3%A9`.
    let pair = "eG9yK2NvbnNvbGU6czNjcjN0JTJGd2l0aCUyQm9kZCUyNmNoYXJzJTNEJTdFJUMzJUE5";
    assert_eq!(
        String::from_utf8(answer.body).unwrap(),
        format!("application/x-www-form-urlencoded\nBasic {pair}\ncode=c")
    );
}

#[tokio::test]
async fn posts_a_form_without_authorization() {
    let client = Link::new(&echo().await).unwrap();
    let answer = client
        .post_form("/token", &[("client_id", "client")], None)
        .await
        .unwrap();
    assert_eq!(
        String::from_utf8(answer.body).unwrap(),
        "application/x-www-form-urlencoded\nnone\nclient_id=client"
    );
}

#[tokio::test]
async fn posts_no_form_to_another_address_or_over_its_limit() {
    let client = Link::new("http://127.0.0.1:9").unwrap();
    let outcome = client
        .post_form("http://127.0.0.1:1/token", &[("code", "c")], None)
        .await;
    assert!(matches!(outcome, Err(ClientError::OtherAddress(_))));
    let small = Link::new(&echo().await).unwrap().with_answer_limit(8);
    let outcome = small.post_form("/token", &[("code", "c")], None).await;
    assert!(
        matches!(outcome, Err(ClientError::TooLarge(8))),
        "{outcome:?}"
    );
}
