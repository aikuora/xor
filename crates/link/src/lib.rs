//! The HTTP client a unit uses to call another `Xor` unit, `egress` a connector's external system
//! or an OIDC provider, and `cli` a platform or GitHub: one base URL per client, and nothing else.
//! It refuses any address outside that base, follows no redirect, uses no proxy, and refuses any
//! answer over its size limit. A streamed answer is read as it arrives, within its own size, total
//! deadline and longest silence. With `tls`, a client of another unit trusts only the
//! installation's authority; with `serve`, a unit serves its API over TLS 1.3.

use std::net::IpAddr;
use std::time::Duration;

/// The URL type `link` parses every address with, so a unit reads addresses as `link` reaches them.
pub use reqwest::Url;
/// The headers a streamed request carries and its answer gives, as the `http` crate holds them.
pub use reqwest::header::HeaderMap;
use reqwest::{Client, Method, RequestBuilder, header, redirect};
use serde::Serialize;
use serde::de::DeserializeOwned;

#[cfg(feature = "tls")]
mod internal;
#[cfg(feature = "serve")]
mod serve;
mod stream;
#[cfg(test)]
mod tests;
#[cfg(test)]
#[cfg(all(feature = "tls", feature = "serve"))]
mod tls_tests;

#[cfg(feature = "tls")]
pub use internal::Authority;
#[cfg(feature = "serve")]
pub use serve::{HANDSHAKE_LIMIT, Identity, ServeError, TlsListener};
pub use stream::{StreamLimits, StreamRequest, Streamed};

/// The largest answer read unless the client says otherwise.
pub const DEFAULT_ANSWER_LIMIT_BYTES: usize = 1024 * 1024;
/// How long one exchange may take, connecting included: a call still unanswered after it has
/// failed, so whoever waits on a call sent through `link` waits no longer than this.
pub const CALL_TIME_LIMIT: Duration = Duration::from_secs(30);
/// The header that names one request however often it is sent, so a system that keeps it applies
/// that request once.
const IDEMPOTENCY_KEY: &str = "idempotency-key";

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
    #[error("the answer took over {0:?}")]
    TooSlow(Duration),
    #[error("the answer was silent for {0:?}")]
    Silent(Duration),
    #[error("the answer is not the expected JSON: {0}")]
    InvalidAnswer(#[from] serde_json::Error),
    #[error("the exchange failed: {0}")]
    Exchange(#[from] reqwest::Error),
    #[cfg(feature = "tls")]
    #[error("TLS could not be set up: {0}")]
    Tls(#[from] rustls::Error),
    #[cfg(feature = "tls")]
    #[error("`{0}` is another unit's address neither in https nor on the loopback")]
    NotInternal(String),
    #[cfg(feature = "tls")]
    #[error("`{0}` holds no certificate of an authority in PEM")]
    Authority(String),
}

/// One request: its method, its path below the base URL, an optional bearer credential, and an
/// optional JSON body.
pub struct Outgoing<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub bearer: Option<&'a str>,
    pub body: Option<Vec<u8>>,
}

/// An OAuth client's id and secret, sent as an HTTP Basic pair, `Authorization: Basic` over
/// `user:password` (RFC 7617), with each first form-encoded as RFC 6749, section 2.3.1, says.
pub struct Basic<'a> {
    pub user: &'a str,
    pub password: &'a str,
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

/// HTTPS with rustls on the aws-lc-rs provider, with post-quantum key exchange, trusting the
/// system's certificate store, set on this client alone so no process-wide provider is installed.
#[cfg(feature = "tls")]
fn with_tls(builder: reqwest::ClientBuilder) -> Result<reqwest::ClientBuilder, ClientError> {
    use rustls_platform_verifier::BuilderVerifierExt;
    let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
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

/// The key of the pair of units a client calls with, sent as the bearer credential of every
/// request that names none of its own; nothing prints it.
#[derive(Clone)]
struct Key(std::sync::Arc<str>);

impl std::fmt::Debug for Key {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("[key]")
    }
}

#[derive(Debug, Clone)]
pub struct Link {
    base: Url,
    http: Client,
    answer_limit: usize,
    key: Option<Key>,
}

/// Whether `url` names this machine: `localhost`, or a loopback address, where only the tests'
/// in-process fakes listen.
#[must_use]
pub fn on_loopback(url: &Url) -> bool {
    match url.host_str() {
        Some("localhost") => true,
        Some(host) => host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<IpAddr>()
            .is_ok_and(|address| address.is_loopback()),
        None => false,
    }
}

/// `base` as a URL, which must be http or https with a host.
fn base_url(base: &str) -> Result<Url, ClientError> {
    let parsed = Url::parse(base).map_err(|_| ClientError::InvalidBase(base.to_owned()))?;
    if !matches!(parsed.scheme(), "http" | "https") || !parsed.has_host() {
        return Err(ClientError::InvalidBase(base.to_owned()));
    }
    Ok(parsed)
}

/// What every client is built with: no redirect, no proxy, and the time a call may take.
fn client_builder() -> reqwest::ClientBuilder {
    Client::builder()
        .redirect(redirect::Policy::none())
        .no_proxy()
        .timeout(CALL_TIME_LIMIT)
}

impl Link {
    /// A client of `base`, such as `https://notes.acme.example`, trusting the system's
    /// certificate store over https.
    ///
    /// # Errors
    ///
    /// When `base` is not an http or https URL, or the HTTP client cannot be built.
    pub fn new(base: &str) -> Result<Self, ClientError> {
        Self::built(base_url(base)?, with_tls(client_builder())?)
    }

    /// A client of `base` built by `builder`, reading answers of at most the default limit.
    fn built(base: Url, builder: reqwest::ClientBuilder) -> Result<Self, ClientError> {
        Ok(Self {
            base,
            http: builder.build()?,
            answer_limit: DEFAULT_ANSWER_LIMIT_BYTES,
            key: None,
        })
    }

    /// The same client, sending `key` as the bearer credential of every request that names none of
    /// its own, as a unit calls another with the key of their pair.
    #[must_use]
    pub fn with_key(mut self, key: &str) -> Self {
        self.key = Some(Key(std::sync::Arc::from(key)));
        self
    }

    /// `request` with the client's key as its bearer credential, when it has one.
    fn keyed(&self, request: RequestBuilder) -> RequestBuilder {
        match &self.key {
            Some(Key(key)) => request.bearer_auth(key),
            None => request,
        }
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

    /// Puts `body` at `path` as `content_type`, bytes that are not JSON, such as a component as
    /// `application/wasm`.
    ///
    /// # Errors
    ///
    /// When `path` leads elsewhere, the exchange fails or the answer is over the limit.
    pub async fn put(
        &self,
        path: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Result<Answer, ClientError> {
        let request = self
            .keyed(self.http.put(self.url(path)?))
            .header(header::CONTENT_TYPE, content_type)
            .body(body);
        self.answer(request).await
    }

    /// Posts `fields` to `path` as `application/x-www-form-urlencoded`, with `basic` as its
    /// authorization when given, as an OAuth token endpoint takes a grant.
    ///
    /// # Errors
    ///
    /// When `path` leads elsewhere, the exchange fails or the answer is over the limit.
    pub async fn post_form(
        &self,
        path: &str,
        fields: &[(&str, &str)],
        basic: Option<Basic<'_>>,
    ) -> Result<Answer, ClientError> {
        let mut request = self.http.post(self.url(path)?).form(fields);
        if let Some(basic) = basic {
            let password = self.form_encoded(basic.password);
            request = request.basic_auth(self.form_encoded(basic.user), Some(password));
        }
        self.answer(request).await
    }

    /// `text` as `application/x-www-form-urlencoded` writes it, written by the URL parser's own
    /// form serializer into a copy of the base's query.
    fn form_encoded(&self, text: &str) -> String {
        let mut scratch = self.base.clone();
        scratch.query_pairs_mut().clear().append_key_only(text);
        scratch.query().unwrap_or_default().to_owned()
    }

    /// Sends one request and reads its answer.
    ///
    /// # Errors
    ///
    /// When the method is invalid, the path leads elsewhere, the exchange fails or the answer is
    /// over the limit.
    pub async fn send(&self, outgoing: Outgoing<'_>) -> Result<Answer, ClientError> {
        let request = self.request(outgoing)?;
        self.answer(request).await
    }

    /// Sends `outgoing` as `send` does, with `key` as its `Idempotency-Key`, so an external system
    /// that keeps that header applies it once however often it is sent.
    ///
    /// # Errors
    ///
    /// As `send`, and when `key` is not a header's value.
    pub async fn send_idempotent(
        &self,
        outgoing: Outgoing<'_>,
        key: &str,
    ) -> Result<Answer, ClientError> {
        let request = self.request(outgoing)?.header(IDEMPOTENCY_KEY, key);
        self.answer(request).await
    }

    /// The request `outgoing` names, refusing an invalid method or a path that leads elsewhere.
    fn request(&self, outgoing: Outgoing<'_>) -> Result<RequestBuilder, ClientError> {
        let method = Method::from_bytes(outgoing.method.as_bytes())
            .map_err(|_| ClientError::InvalidMethod(outgoing.method.to_owned()))?;
        let mut request = self.http.request(method, self.url(outgoing.path)?);
        request = match outgoing.bearer {
            Some(secret) => request.bearer_auth(secret),
            None => self.keyed(request),
        };
        if let Some(body) = outgoing.body {
            request = request
                .header(header::CONTENT_TYPE, "application/json")
                .body(body);
        }
        Ok(request)
    }

    /// Sends `request` and reads its answer, refusing it once it is over the limit.
    async fn answer(&self, request: RequestBuilder) -> Result<Answer, ClientError> {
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
