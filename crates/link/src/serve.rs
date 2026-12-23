//! The one TLS listener every server unit serves its API with: TLS 1.3 alone, with the server's
//! own certificate. Each connection's handshake runs in a task of its own and is dropped once
//! `HANDSHAKE_LIMIT` passes, so a client that stalls its handshake holds up no other connection;
//! axum gets only the connections whose handshake finished.

use std::io;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::pem::PemObject as _;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

/// How long a connection's handshake may take before it is dropped.
pub const HANDSHAKE_LIMIT: Duration = Duration::from_secs(10);
/// How long to wait before accepting again when the system refuses to, as when it is out of file
/// descriptors, so the listener does not spin.
const ACCEPT_PAUSE: Duration = Duration::from_secs(1);

#[derive(Debug, thiserror::Error)]
pub enum ServeError {
    #[error("`{0}` holds no certificate in PEM")]
    Certificate(String),
    #[error("`{0}` holds no private key in PEM")]
    Key(String),
    #[error("the certificate and its key cannot serve TLS: {0}")]
    Tls(#[from] rustls::Error),
}

/// A server's certificate chain and its private key, which it serves TLS 1.3 with.
// It never derives `Debug`, so its private key cannot be printed.
#[derive(Clone)]
pub struct Identity {
    config: Arc<rustls::ServerConfig>,
}

impl Identity {
    /// The certificate chain in `certificate` and the private key in `key`, both in PEM, read
    /// once at start.
    ///
    /// # Errors
    ///
    /// When either file cannot be read or holds nothing of its kind, or the key does not go with
    /// the certificate.
    pub fn read(certificate: &Path, key: &Path) -> Result<Self, ServeError> {
        let no_chain = || ServeError::Certificate(certificate.display().to_string());
        let chain: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(certificate)
            .map_err(|_| no_chain())?
            .collect::<Result<_, _>>()
            .map_err(|_| no_chain())?;
        if chain.is_empty() {
            return Err(no_chain());
        }
        let key = PrivateKeyDer::from_pem_file(key)
            .map_err(|_| ServeError::Key(key.display().to_string()))?;
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_no_client_auth()
            .with_single_cert(chain, key)?;
        Ok(Self {
            config: Arc::new(config),
        })
    }
}

/// A TCP listener whose connections axum reads only once their TLS handshake finished.
pub struct TlsListener {
    tcp: TcpListener,
    acceptor: TlsAcceptor,
    handshakes: JoinSet<Option<(TlsStream<TcpStream>, SocketAddr)>>,
}

impl TlsListener {
    /// Serves `identity` on the connections `tcp` accepts.
    #[must_use]
    pub fn new(tcp: TcpListener, identity: &Identity) -> Self {
        Self {
            tcp,
            acceptor: TlsAcceptor::from(Arc::clone(&identity.config)),
            handshakes: JoinSet::new(),
        }
    }

    /// Starts the handshake of a connection just accepted, in a task of its own.
    async fn shake(&mut self, accepted: io::Result<(TcpStream, SocketAddr)>) {
        match accepted {
            Ok((stream, address)) => {
                let acceptor = self.acceptor.clone();
                self.handshakes.spawn(async move {
                    let shaken = tokio::time::timeout(HANDSHAKE_LIMIT, acceptor.accept(stream));
                    shaken.await.ok()?.ok().map(|tls| (tls, address))
                });
            }
            Err(error) if is_connection_error(&error) => {}
            Err(_) => tokio::time::sleep(ACCEPT_PAUSE).await,
        }
    }
}

/// An error about one connection, which the next accept does not repeat.
fn is_connection_error(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionRefused
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::ConnectionReset
    )
}

impl axum::serve::Listener for TlsListener {
    type Io = TlsStream<TcpStream>;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            tokio::select! {
                accepted = self.tcp.accept() => self.shake(accepted).await,
                Some(shaken) = self.handshakes.join_next() => {
                    if let Ok(Some(finished)) = shaken {
                        return finished;
                    }
                }
            }
        }
    }

    fn local_addr(&self) -> io::Result<Self::Addr> {
        self.tcp.local_addr()
    }
}
