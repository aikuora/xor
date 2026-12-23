use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use axum::Router;
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::{post, put};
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

/// A server on a free local port that answers every `POST /notes` with the idempotency key and
/// the authorization it received, one per line.
async fn keys() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route(
        "/notes",
        post(|headers: HeaderMap| async move {
            let header = |name: &str| {
                headers
                    .get(name)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("none")
                    .to_owned()
            };
            format!("{}\n{}", header("idempotency-key"), header("authorization"))
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await });
    format!("http://{address}")
}

#[tokio::test]
async fn sends_an_idempotency_key_only_when_asked_beside_the_bearer_credential() {
    let client = Link::new(&keys().await).unwrap();
    let outgoing = || Outgoing {
        method: "POST",
        path: "/notes",
        bearer: Some("a-key"),
        body: Some(b"{}".to_vec()),
    };
    let step = "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b";
    let keyed = client.send_idempotent(outgoing(), step).await.unwrap();
    let seen = String::from_utf8(keyed.body).unwrap();
    assert_eq!(seen, format!("{step}\nBearer a-key"));
    let plain = client.send(outgoing()).await.unwrap();
    assert_eq!(String::from_utf8(plain.body).unwrap(), "none\nBearer a-key");
    let elsewhere = Outgoing {
        path: "//elsewhere.example/notes",
        ..outgoing()
    };
    assert!(matches!(
        client.send_idempotent(elsewhere, step).await,
        Err(ClientError::OtherAddress(_))
    ));
}

#[tokio::test]
async fn a_client_sends_its_key_unless_a_request_names_its_own_bearer() {
    let client = Link::new(&keys().await).unwrap().with_key("pair-key");
    let outgoing = |bearer| Outgoing {
        method: "POST",
        path: "/notes",
        bearer,
        body: None,
    };
    let keyed = client.send(outgoing(None)).await.unwrap();
    assert_eq!(
        String::from_utf8(keyed.body).unwrap(),
        "none\nBearer pair-key"
    );
    let posted = client.post_json("/notes", &()).await.unwrap();
    assert_eq!(
        String::from_utf8(posted.body).unwrap(),
        "none\nBearer pair-key"
    );
    let own = client.send(outgoing(Some("a-key"))).await.unwrap();
    assert_eq!(String::from_utf8(own.body).unwrap(), "none\nBearer a-key");
    assert!(!format!("{client:?}").contains("pair-key"));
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

#[tokio::test]
async fn puts_bytes_as_their_media_type_with_its_key_and_nowhere_else() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route(
        "/component",
        put(|headers: HeaderMap, body: axum::body::Bytes| async move {
            let kind = headers[header::CONTENT_TYPE].to_str().unwrap().to_owned();
            let key = headers[header::AUTHORIZATION].to_str().unwrap().to_owned();
            format!("{kind} {} {key}", body.len())
        }),
    );
    tokio::spawn(async move { axum::serve(listener, app).await });
    let base = format!("http://{address}");
    let client = Link::new(&base).unwrap().with_key("pair-key");
    let answer = client
        .put("/component", "application/wasm", vec![0, 97, 115, 109, 255])
        .await
        .unwrap();
    assert_eq!(
        String::from_utf8(answer.body).unwrap(),
        "application/wasm 5 Bearer pair-key"
    );
    let outcome = client
        .put(
            "http://127.0.0.1:1/component",
            "application/wasm",
            Vec::new(),
        )
        .await;
    assert!(matches!(outcome, Err(ClientError::OtherAddress(_))));
}

/// What a raw server writes, one step at a time.
enum Step {
    Write(&'static str),
    Pause(std::time::Duration),
}

/// A server on a free local port that answers one request by writing `steps` as they come, and
/// gives back the request it read.
async fn raw(steps: Vec<Step>) -> (String, tokio::sync::oneshot::Receiver<String>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (seen, request) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut read = vec![0; 4096];
        let length = stream.read(&mut read).await.unwrap();
        let _ = seen.send(String::from_utf8_lossy(&read[..length]).into_owned());
        for step in steps {
            match step {
                Step::Write(text) => stream.write_all(text.as_bytes()).await.unwrap(),
                Step::Pause(time) => tokio::time::sleep(time).await,
            }
        }
    });
    (base, request)
}

const HEAD: &str = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nx-seen: yes\r\ntransfer-encoding: chunked\r\n\r\n";

fn limits(bytes: usize, total_ms: u64, silence_ms: u64) -> StreamLimits {
    StreamLimits {
        bytes,
        total: std::time::Duration::from_millis(total_ms),
        silence: std::time::Duration::from_millis(silence_ms),
    }
}

fn streamed(path: &str) -> StreamRequest<'_> {
    let mut headers = HeaderMap::new();
    headers.insert("x-api-key", "a-key".parse().unwrap());
    StreamRequest {
        method: "POST",
        path,
        headers,
        body: b"{}".to_vec(),
    }
}

/// Every piece of `answer` until it ends or fails.
async fn pieces(answer: &mut Streamed) -> Result<Vec<String>, ClientError> {
    let mut read = Vec::new();
    while let Some(piece) = answer.next().await? {
        read.push(String::from_utf8(piece).unwrap());
    }
    Ok(read)
}

#[tokio::test]
async fn streams_each_piece_as_it_comes_with_the_headers_both_ways() {
    let steps = vec![
        Step::Write(HEAD),
        Step::Write("3\r\none\r\n"),
        Step::Pause(std::time::Duration::from_millis(30)),
        Step::Write("3\r\ntwo\r\n0\r\n\r\n"),
    ];
    let (base, request) = raw(steps).await;
    let client = Link::new(&base).unwrap();
    let mut answer = client
        .send_streaming(streamed("/v1/messages"), limits(64, 5_000, 1_000))
        .await
        .unwrap();
    assert_eq!(
        (answer.status, &answer.headers["x-seen"]),
        (200, &"yes".parse().unwrap())
    );
    assert_eq!(pieces(&mut answer).await.unwrap(), ["one", "two"]);
    let request = request.await.unwrap();
    assert!(
        request.starts_with("POST /v1/messages HTTP/1.1"),
        "{request}"
    );
    assert!(request.contains("x-api-key: a-key"), "{request}");
}

#[tokio::test]
async fn cuts_an_answer_over_its_size() {
    let steps = vec![Step::Write(HEAD), Step::Write("6\r\nsix by\r\n0\r\n\r\n")];
    let (base, _) = raw(steps).await;
    let mut answer = Link::new(&base)
        .unwrap()
        .send_streaming(streamed("/x"), limits(5, 5_000, 1_000))
        .await
        .unwrap();
    let outcome = pieces(&mut answer).await;
    assert!(
        matches!(outcome, Err(ClientError::TooLarge(5))),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn cuts_an_endless_answer_at_its_deadline() {
    let mut steps = vec![Step::Write(HEAD)];
    for _ in 0..100 {
        steps.push(Step::Write("1\r\na\r\n"));
        steps.push(Step::Pause(std::time::Duration::from_millis(20)));
    }
    let (base, _) = raw(steps).await;
    let mut answer = Link::new(&base)
        .unwrap()
        .send_streaming(streamed("/x"), limits(1024, 200, 1_000))
        .await
        .unwrap();
    let outcome = pieces(&mut answer).await;
    assert!(
        matches!(outcome, Err(ClientError::TooSlow(_))),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn cuts_a_silence_before_the_head_or_between_two_pieces() {
    let quiet = std::time::Duration::from_secs(5);
    let (base, _) = raw(vec![Step::Pause(quiet)]).await;
    let client = Link::new(&base).unwrap();
    let outcome = client
        .send_streaming(streamed("/x"), limits(64, 5_000, 100))
        .await;
    assert!(
        matches!(outcome, Err(ClientError::Silent(_))),
        "{outcome:?}"
    );
    let steps = vec![
        Step::Write(HEAD),
        Step::Write("1\r\na\r\n"),
        Step::Pause(quiet),
    ];
    let (base, _) = raw(steps).await;
    let mut answer = Link::new(&base)
        .unwrap()
        .send_streaming(streamed("/x"), limits(64, 5_000, 100))
        .await
        .unwrap();
    assert_eq!(answer.next().await.unwrap().unwrap(), b"a");
    let outcome = answer.next().await;
    assert!(
        matches!(outcome, Err(ClientError::Silent(_))),
        "{outcome:?}"
    );
}

#[tokio::test]
async fn streams_nothing_to_another_address() {
    let client = Link::new("http://127.0.0.1:9/v1").unwrap();
    let outcome = client
        .send_streaming(streamed("/v2/responses"), limits(64, 5_000, 1_000))
        .await;
    assert!(matches!(outcome, Err(ClientError::OtherAddress(_))));
}

#[test]
fn an_address_below_the_base_gives_its_path_and_query() {
    let client = Link::new("https://api.openai.com/v1").unwrap();
    assert_eq!(
        client
            .path_of("https://api.openai.com/v1/responses?x=1")
            .unwrap(),
        "/v1/responses?x=1"
    );
    for elsewhere in [
        "https://api.openai.com/v2/responses",
        "http://api.openai.com/v1/responses",
        "https://api.openai.com:8443/v1/responses",
        "https://other.example/v1/responses",
        "/v1/responses",
    ] {
        assert!(
            matches!(client.path_of(elsewhere), Err(ClientError::OtherAddress(_))),
            "{elsewhere}"
        );
    }
}

#[test]
fn only_localhost_and_loopback_addresses_are_on_the_loopback() {
    for (address, loopback) in [
        ("http://localhost:8080", true),
        ("http://127.0.0.1:8080", true),
        ("http://127.3.2.1", true),
        ("http://[::1]:8080", true),
        ("https://vault:8080", false),
        ("http://10.0.0.7", false),
        ("http://localhost.example", false),
        ("http://[::2]", false),
        ("postgres://xor@127.0.0.1:5432/x", true),
        ("postgres://xor@postgres:5432/x", false),
    ] {
        assert_eq!(
            on_loopback(&Url::parse(address).unwrap()),
            loopback,
            "{address}"
        );
    }
}
