use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::routing::post;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

use super::*;

/// Well under `HANDSHAKE_LIMIT`: a request that takes longer waited on another's handshake.
const PROMPTLY: Duration = Duration::from_secs(5);

/// A folder of this test alone, emptied.
fn scratch(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("link-tls-{}-{name}", std::process::id()));
    let _absent = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// The client side of `authority`, as a unit reads it from its file.
fn trusting(authority: &keys::Authority, folder: &std::path::Path) -> Authority {
    let path = folder.join("ca.pem");
    std::fs::write(&path, authority.pem()).unwrap();
    Authority::read(&path).unwrap()
}

/// A TLS listener on a free local port serving a certificate for `name` that `authority`
/// signed, answering every `POST /answer` with `ok`.
async fn serving(authority: &keys::Authority, name: &str, folder: &std::path::Path) -> SocketAddr {
    let issued = authority.issue(name).unwrap();
    let (certificate, key) = (folder.join("server.pem"), folder.join("server.key"));
    std::fs::write(&certificate, &issued.certificate).unwrap();
    std::fs::write(&key, &issued.key).unwrap();
    let identity = Identity::read(&certificate, &key).unwrap();
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = tcp.local_addr().unwrap();
    let app = Router::new().route("/answer", post(|| async { "ok" }));
    tokio::spawn(async move { axum::serve(TlsListener::new(tcp, &identity), app).await });
    address
}

/// A raw TCP connection to a test's own listener, as a client that speaks no TLS, or stalls.
#[expect(
    clippy::disallowed_methods,
    reason = "the tests reach their own listener below TLS"
)]
async fn raw(address: SocketAddr) -> TcpStream {
    TcpStream::connect(address).await.unwrap()
}

fn at_localhost(address: SocketAddr) -> String {
    format!("https://localhost:{}", address.port())
}

/// Why a client trusting `trusted` refused the server at `address`, as rustls names it.
async fn refusal(address: SocketAddr, trusted: &Authority) -> String {
    let client = Link::internal(&at_localhost(address), trusted).unwrap();
    let outcome = client.post_json("/answer", &"hello").await;
    let Err(ClientError::Exchange(error)) = outcome else {
        panic!("not refused in TLS: {outcome:?}");
    };
    format!("{error:?}")
}

#[tokio::test]
async fn a_client_reaches_a_server_its_authority_certified_for_that_name() {
    let folder = scratch("reaches");
    let authority = keys::Authority::new().unwrap();
    let address = serving(&authority, "localhost", &folder).await;
    let client = Link::internal(&at_localhost(address), &trusting(&authority, &folder)).unwrap();
    let answer = client.post_json("/answer", &"hello").await.unwrap();
    assert_eq!((answer.status, answer.body.as_slice()), (200, &b"ok"[..]));
}

#[tokio::test]
async fn a_server_another_authority_certified_is_refused() {
    let folder = scratch("other-authority");
    let address = serving(&keys::Authority::new().unwrap(), "localhost", &folder).await;
    let other = trusting(&keys::Authority::new().unwrap(), &folder);
    // Every installation's authority bears the same name, so the client finds the one it trusts as
    // the issuer, and its signature does not match.
    let why = refusal(address, &other).await;
    assert!(why.contains("InvalidCertificate(BadSignature)"), "{why}");
}

#[tokio::test]
async fn a_server_certified_for_another_name_is_refused() {
    let folder = scratch("other-name");
    let authority = keys::Authority::new().unwrap();
    let address = serving(&authority, "vault", &folder).await;
    let trusted = trusting(&authority, &folder);
    let why = refusal(address, &trusted).await;
    assert!(why.contains("InvalidCertificate(NotValidForName"), "{why}");
}

#[tokio::test]
async fn plain_http_to_the_listener_gets_no_answer() {
    let folder = scratch("plain");
    let address = serving(&keys::Authority::new().unwrap(), "localhost", &folder).await;
    let plain = Link::new(&format!("http://{address}")).unwrap();
    assert!(plain.post_json("/answer", &"hello").await.is_err());
    let mut plain = raw(address).await;
    plain
        .write_all(b"POST /answer HTTP/1.1\r\nHost: localhost\r\nContent-Length: 0\r\n\r\n")
        .await
        .unwrap();
    let mut answered = Vec::new();
    let _closed = plain.read_to_end(&mut answered).await;
    assert!(!answered.starts_with(b"HTTP/"), "{answered:?}");
}

#[tokio::test]
async fn a_client_of_tls_1_2_alone_is_refused() {
    let folder = scratch("tls12");
    let authority = keys::Authority::new().unwrap();
    let address = serving(&authority, "localhost", &folder).await;
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS12])
        .unwrap()
        .with_root_certificates(Arc::clone(&trusting(&authority, &folder).roots))
        .with_no_client_auth();
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let tcp = raw(address).await;
    let name = rustls::pki_types::ServerName::try_from("localhost").unwrap();
    assert!(connector.connect(name, tcp).await.is_err());
}

#[tokio::test]
async fn a_stalled_handshake_holds_up_no_other_connection() {
    let folder = scratch("stalled");
    let authority = keys::Authority::new().unwrap();
    let address = serving(&authority, "localhost", &folder).await;
    let mut stalled = Vec::new();
    for _ in 0..3 {
        let mut connection = raw(address).await;
        connection.write_all(&[0x16, 0x03, 0x01]).await.unwrap();
        stalled.push(connection);
    }
    let client = Link::internal(&at_localhost(address), &trusting(&authority, &folder)).unwrap();
    let answered = tokio::time::timeout(PROMPTLY, client.post_json("/answer", &"hello")).await;
    assert_eq!(answered.unwrap().unwrap().status, 200);
    drop(stalled);
}

#[test]
fn another_units_address_is_https_unless_it_is_on_the_loopback() {
    let folder = scratch("addresses");
    let authority = trusting(&keys::Authority::new().unwrap(), &folder);
    for refused in [
        "http://vault:8080",
        "http://10.0.0.7:8080",
        "http://localhost.example",
    ] {
        assert!(
            matches!(
                Link::internal(refused, &authority),
                Err(ClientError::NotInternal(_))
            ),
            "{refused}"
        );
    }
    for taken in [
        "https://vault:8080",
        "http://127.0.0.1:8080",
        "http://localhost:8080",
        "http://[::1]:8080",
    ] {
        assert!(Link::internal(taken, &authority).is_ok(), "{taken}");
    }
    assert!(matches!(
        Link::internal("ftp://vault", &authority),
        Err(ClientError::InvalidBase(_))
    ));
}

#[test]
fn an_authority_or_an_identity_file_without_its_kind_of_pem_is_refused() {
    let folder = scratch("files");
    let issued = keys::Authority::new().unwrap().issue("vault").unwrap();
    let (certificate, key, junk) = (
        folder.join("vault.pem"),
        folder.join("vault.key"),
        folder.join("junk"),
    );
    std::fs::write(&certificate, &issued.certificate).unwrap();
    std::fs::write(&key, &issued.key).unwrap();
    std::fs::write(&junk, "not a certificate").unwrap();
    let missing = folder.join("missing");
    for refused in [&junk, &key, &missing] {
        assert!(
            matches!(Authority::read(refused), Err(ClientError::Authority(_))),
            "{}",
            refused.display()
        );
    }
    assert!(Identity::read(&certificate, &key).is_ok());
    assert!(matches!(
        Identity::read(&junk, &key),
        Err(ServeError::Certificate(_))
    ));
    assert!(matches!(
        Identity::read(&certificate, &junk),
        Err(ServeError::Key(_))
    ));
    let other = keys::Authority::new().unwrap().issue("vault").unwrap();
    std::fs::write(&junk, &other.key).unwrap();
    assert!(matches!(
        Identity::read(&certificate, &junk),
        Err(ServeError::Tls(_))
    ));
}
