//! The HTTP client a unit uses to call another `Xor` unit, and `egress` a connector's external
//! system: one base URL the operator configures per client, and nothing else. It refuses any address outside that base, follows no redirect, uses
//! no proxy, and refuses any answer over its size limit.

use std::time::Duration;

use reqwest::{Client, Method, Url, header, redirect};
use serde::Serialize;
use serde::de::DeserializeOwned;

#[cfg(test)]
mod tests;

/// The largest answer read unless the client says otherwise.
pub const DEFAULT_ANSWER_LIMIT_BYTES: usize = 1024 * 1024;
/// How long one exchange may take, connecting included.
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    #[error("`{0}` is not an http or https base URL")]
    InvalidBase(String),
    #[error("`{0}` is outside the configured base URL")]
    OtherAddress(String),
    #[error("`{0}` is not an HTTP method")]
    InvalidMethod(String),
    #[error("the answer is over {0} bytes")]
    TooLarge(usize),
    #[error("the answer is not the expected JSON: {0}")]
    InvalidAnswer(#[from] serde_json::Error),
    #[error("the exchange failed: {0}")]
    Exchange(#[from] reqwest::Error),
    #[cfg(feature = "tls")]
    #[error("TLS could not be set up: {0}")]
    Tls(#[from] rustls::Error),
}

/// One request: its method, its path below the base URL, an optional bearer credential, and an
/// optional JSON body.
pub struct Outgoing<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub bearer: Option<&'a str>,
    pub body: Option<Vec<u8>>,
}

/// What came back: the status and the body, at most the client's limit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Answer {
    /// The body read as JSON.
    ///
    /// # Errors
    ///
    /// When the body is not JSON of the type `T`.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, ClientError> {
        Ok(serde_json::from_slice(&self.body)?)
    }
}

/// HTTPS with rustls on the ring provider, trusting the system's certificate store, set on this
/// client alone so no process-wide provider is installed.
#[cfg(feature = "tls")]
fn with_tls(builder: reqwest::ClientBuilder) -> Result<reqwest::ClientBuilder, ClientError> {
    use rustls_platform_verifier::BuilderVerifierExt;
    #[expect(
        deprecated,
        reason = "ring is the agreed provider; rustls deprecates it for lacking post-quantum key exchange"
    )]
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let config = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()?
        .with_platform_verifier()?
        .with_no_client_auth();
    Ok(builder.tls_backend_preconfigured(config))
}

/// Without `tls`, the client speaks plain HTTP only.
#[cfg(not(feature = "tls"))]
#[expect(
    clippy::unnecessary_wraps,
    reason = "the same signature as the `tls` build's"
)]
fn with_tls(builder: reqwest::ClientBuilder) -> Result<reqwest::ClientBuilder, ClientError> {
    Ok(builder)
}

#[derive(Debug, Clone)]
pub struct Link {
    base: Url,
    http: Client,
    answer_limit: usize,
}

impl Link {
    /// A client of `base`, such as `http://conductor:8081`.
    ///
    /// # Errors
    ///
    /// When `base` is not an http or https URL, or the HTTP client cannot be built.
    pub fn new(base: &str) -> Result<Self, ClientError> {
        let parsed = Url::parse(base).map_err(|_| ClientError::InvalidBase(base.to_owned()))?;
        if !matches!(parsed.scheme(), "http" | "https") || !parsed.has_host() {
            return Err(ClientError::InvalidBase(base.to_owned()));
        }
        let http = with_tls(
            Client::builder()
                .redirect(redirect::Policy::none())
                .no_proxy()
                .timeout(TIMEOUT),
        )?
        .build()?;
        Ok(Self {
            base: parsed,
            http,
            answer_limit: DEFAULT_ANSWER_LIMIT_BYTES,
        })
    }

    /// The same client, reading answers of at most `bytes`.
    #[must_use]
    pub fn with_answer_limit(mut self, bytes: usize) -> Self {
        self.answer_limit = bytes;
        self
    }

    /// The URL of `path` below the base, refusing any path that leads elsewhere.
    ///
    /// # Errors
    ///
    /// When `path` is not below the base URL.
    pub fn url(&self, path: &str) -> Result<Url, ClientError> {
        let other = || ClientError::OtherAddress(path.to_owned());
        if !path.starts_with('/') || path.starts_with("//") {
            return Err(other());
        }
        let url = self.base.join(path).map_err(|_| other())?;
        let prefix = self.base.path().trim_end_matches('/');
        let below = url.origin() == self.base.origin()
            && (url.path() == prefix || url.path().starts_with(&format!("{prefix}/")));
        below.then_some(url).ok_or_else(other)
    }

    /// Posts `body` as JSON to `path`.
    ///
    /// # Errors
    ///
    /// When `path` leads elsewhere, the exchange fails or the answer is over the limit.
    pub async fn post_json(
        &self,
        path: &str,
        body: &impl Serialize,
    ) -> Result<Answer, ClientError> {
        let outgoing = Outgoing {
            method: "POST",
            path,
            bearer: None,
            body: Some(serde_json::to_vec(body)?),
        };
        self.send(outgoing).await
    }

    /// Sends one request and reads its answer.
    ///
    /// # Errors
    ///
    /// When the method is invalid, the path leads elsewhere, the exchange fails or the answer is
    /// over the limit.
    pub async fn send(&self, outgoing: Outgoing<'_>) -> Result<Answer, ClientError> {
        let method = Method::from_bytes(outgoing.method.as_bytes())
            .map_err(|_| ClientError::InvalidMethod(outgoing.method.to_owned()))?;
        let mut request = self.http.request(method, self.url(outgoing.path)?);
        if let Some(secret) = outgoing.bearer {
            request = request.bearer_auth(secret);
        }
        if let Some(body) = outgoing.body {
            request = request
                .header(header::CONTENT_TYPE, "application/json")
                .body(body);
        }
        let mut response = request.send().await?;
        let status = response.status().as_u16();
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            if body.len() + chunk.len() > self.answer_limit {
                return Err(ClientError::TooLarge(self.answer_limit));
            }
            body.extend_from_slice(&chunk);
        }
        Ok(Answer { status, body })
    }
}
