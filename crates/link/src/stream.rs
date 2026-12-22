//! A streamed answer, read piece by piece as it arrives, within its own limits: a size, a total
//! deadline from sending, and the longest silence before its head or between two pieces. The
//! one-base, no-redirect and no-proxy rules are the client's, as for every other send.

use std::time::Duration;

use reqwest::header::HeaderMap;
use reqwest::{Method, Response};
use tokio::time::{Instant, timeout_at};

use crate::{ClientError, Link};

/// How much later than the stream's own deadline the HTTP client's timer ends the exchange, so the
/// stream's deadline, which names its cause, always ends it first.
const CLIENT_TIMER_SLACK: Duration = Duration::from_secs(1);

/// What a streamed answer may be: at most `bytes` in all, read within `total` from sending it,
/// with no silence over `silence` before its head or between two of its pieces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamLimits {
    pub bytes: usize,
    pub total: Duration,
    pub silence: Duration,
}

/// One streamed request: its method, its path below the base URL, the headers it carries as they
/// are, and its body.
pub struct StreamRequest<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

/// A streamed answer: its status and headers, then its body, piece by piece.
#[derive(Debug)]
pub struct Streamed {
    pub status: u16,
    pub headers: HeaderMap,
    response: Response,
    limits: StreamLimits,
    deadline: Instant,
    read: usize,
}

impl Streamed {
    /// The next piece of the body, or `None` once it ended.
    ///
    /// # Errors
    ///
    /// When the body goes over its size, its deadline passes, it is silent too long, or the
    /// exchange fails.
    pub async fn next(&mut self) -> Result<Option<Vec<u8>>, ClientError> {
        let piece = within(self.deadline, self.limits, self.response.chunk()).await??;
        let Some(piece) = piece else {
            return Ok(None);
        };
        self.read = self.read.saturating_add(piece.len());
        if self.read > self.limits.bytes {
            return Err(ClientError::TooLarge(self.limits.bytes));
        }
        Ok(Some(piece.to_vec()))
    }
}

/// `step`, unless the deadline passes or the silence runs out first.
async fn within<T>(
    deadline: Instant,
    limits: StreamLimits,
    step: impl Future<Output = T>,
) -> Result<T, ClientError> {
    let quiet = Instant::now() + limits.silence;
    timeout_at(deadline.min(quiet), step).await.map_err(|_| {
        if deadline <= quiet {
            ClientError::TooSlow(limits.total)
        } else {
            ClientError::Silent(limits.silence)
        }
    })
}

impl Link {
    /// The path and query of `address` when it is below the base URL, to send it there.
    ///
    /// # Errors
    ///
    /// When `address` is not a URL, or leads anywhere but below the base URL.
    pub fn path_of(&self, address: &str) -> Result<String, ClientError> {
        let other = || ClientError::OtherAddress(address.to_owned());
        let parsed = crate::Url::parse(address).map_err(|_| other())?;
        let mut path = parsed.path().to_owned();
        if let Some(query) = parsed.query() {
            path = format!("{path}?{query}");
        }
        let below = self.url(&path).map_err(|_| other())?;
        (below == parsed).then_some(path).ok_or_else(other)
    }

    /// Sends `request` and gives its answer as it streams, within `limits`.
    ///
    /// # Errors
    ///
    /// When the method is invalid, the path leads elsewhere, the exchange fails, or no head comes
    /// within the deadline or the silence.
    pub async fn send_streaming(
        &self,
        request: StreamRequest<'_>,
        limits: StreamLimits,
    ) -> Result<Streamed, ClientError> {
        let deadline = Instant::now() + limits.total;
        let method = Method::from_bytes(request.method.as_bytes())
            .map_err(|_| ClientError::InvalidMethod(request.method.to_owned()))?;
        let sending = self
            .http
            .request(method, self.url(request.path)?)
            .headers(request.headers)
            .timeout(limits.total.saturating_add(CLIENT_TIMER_SLACK))
            .body(request.body)
            .send();
        let response = within(deadline, limits, sending).await??;
        Ok(Streamed {
            status: response.status().as_u16(),
            headers: response.headers().clone(),
            response,
            limits,
            deadline,
            read: 0,
        })
    }
}
