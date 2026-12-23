//! A client of another of the installation's units: https and TLS 1.3, trusting only the
//! installation's own authority, never the system's roots, so no certificate a public authority
//! issued for a unit's name stands in for that unit. Plain HTTP is taken only on the loopback,
//! where tests serve in-process fakes.

use std::path::Path;
use std::sync::Arc;

use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject as _;

use crate::{ClientError, Link, base_url, client_builder, on_loopback};

/// The installation's authority: the one issuer of every internal server's certificate.
#[derive(Debug, Clone)]
pub struct Authority {
    pub(crate) roots: Arc<rustls::RootCertStore>,
}

impl Authority {
    /// The authority whose certificate `path` holds in PEM, read once at start.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, holds no certificate, or holds one that is not an
    /// authority's.
    pub fn read(path: &Path) -> Result<Self, ClientError> {
        let refused = || ClientError::Authority(path.display().to_string());
        let certificates: Vec<CertificateDer<'static>> = CertificateDer::pem_file_iter(path)
            .map_err(|_| refused())?
            .collect::<Result<_, _>>()
            .map_err(|_| refused())?;
        if certificates.is_empty() {
            return Err(refused());
        }
        let mut roots = rustls::RootCertStore::empty();
        for certificate in certificates {
            roots.add(certificate).map_err(|_| refused())?;
        }
        Ok(Self {
            roots: Arc::new(roots),
        })
    }
}

impl Link {
    /// A client of the unit at `base`, such as `https://vault:8080`, which must answer with a
    /// certificate `authority` signed for that name, over TLS 1.3.
    ///
    /// # Errors
    ///
    /// When `base` is not an http or https URL, is http anywhere but on the loopback, or the
    /// HTTP client cannot be built.
    pub fn internal(base: &str, authority: &Authority) -> Result<Self, ClientError> {
        let parsed = base_url(base)?;
        if parsed.scheme() != "https" && !on_loopback(&parsed) {
            return Err(ClientError::NotInternal(base.to_owned()));
        }
        let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS13])?
            .with_root_certificates(Arc::clone(&authority.roots))
            .with_no_client_auth();
        Self::built(parsed, client_builder().tls_backend_preconfigured(config))
    }
}
