//! How rig reaches a provider: every request it writes goes through `link`'s streaming send, to
//! the one base URL of the provider's kind, with no redirect or proxy, and its answer is read
//! within a size, a total deadline and a longest silence. A request rig writes to another address
//! is refused before anything is sent. `link`'s own failures ride on rig's error, so they tell
//! their cause.

use futures_util::{StreamExt as _, stream};
use link::{ClientError, Link, StreamLimits, StreamRequest, Streamed};
use rig_core::http_client::{
    self, BoxedStream, Bytes, HttpClientExt, LazyBody, MultipartForm, Request, Response,
    StatusCode, StreamingResponse,
};
use rig_core::wasm_compat::WasmCompatSend;

/// A request rig sends in a form egress never sends to a provider.
#[derive(Debug, thiserror::Error)]
#[error("egress sends no multipart request to a model provider")]
pub struct Multipart;

/// The transport of one kind's calls: its `link` and the limits of each answer.
#[derive(Clone)]
pub struct Leaving {
    pub link: Link,
    pub limits: StreamLimits,
}

/// `error` as rig's: what sending again cannot change is permanent, the rest transient.
fn classified(error: ClientError) -> http_client::Error {
    match error {
        ClientError::InvalidBase(_)
        | ClientError::OtherAddress(_)
        | ClientError::InvalidMethod(_)
        | ClientError::TooLarge(_)
        | ClientError::TooSlow(_) => http_client::Error::permanent(error),
        _ => http_client::Error::transient(error),
    }
}

impl Leaving {
    /// Sends `request` and gives its answer as it streams.
    fn streaming(
        &self,
        request: Request<Bytes>,
    ) -> impl Future<Output = http_client::Result<StreamingResponse>> + WasmCompatSend + 'static
    {
        let link = self.link.clone();
        let limits = self.limits;
        async move {
            let (parts, body) = request.into_parts();
            let path = link.path_of(&parts.uri.to_string()).map_err(classified)?;
            let outgoing = StreamRequest {
                method: parts.method.as_str(),
                path: &path,
                headers: parts.headers,
                body: body.to_vec(),
            };
            let streamed = link
                .send_streaming(outgoing, limits)
                .await
                .map_err(classified)?;
            let status =
                StatusCode::from_u16(streamed.status).map_err(http_client::Error::permanent)?;
            let headers = streamed.headers.clone();
            let mut response = Response::new(pieces(streamed));
            *response.status_mut() = status;
            *response.headers_mut() = headers;
            Ok(response)
        }
    }
}

/// The body of `streamed`, piece by piece, ending at its first failure.
fn pieces(streamed: Streamed) -> BoxedStream {
    Box::pin(stream::unfold(Some(streamed), |state| async move {
        let mut streamed = state?;
        match streamed.next().await {
            Ok(Some(piece)) => Some((Ok(Bytes::from(piece)), Some(streamed))),
            Ok(None) => None,
            Err(error) => Some((Err(classified(error)), None)),
        }
    }))
}

/// The whole body of an answer, for rig's requests that are not streamed.
async fn collect(mut body: BoxedStream) -> http_client::Result<Bytes> {
    let mut whole = Vec::new();
    while let Some(piece) = body.next().await {
        whole.extend_from_slice(&piece?);
    }
    Ok(Bytes::from(whole))
}

impl HttpClientExt for Leaving {
    fn send(
        &self,
        request: Request<Bytes>,
    ) -> impl Future<Output = http_client::Result<Response<LazyBody>>> + WasmCompatSend + 'static
    {
        let streaming = self.streaming(request);
        async move {
            let (parts, body) = streaming.await?.into_parts();
            let lazy: LazyBody = Box::pin(collect(body));
            Ok(Response::from_parts(parts, lazy))
        }
    }

    fn send_multipart(
        &self,
        _request: Request<MultipartForm>,
    ) -> impl Future<Output = http_client::Result<Response<LazyBody>>> + WasmCompatSend + 'static
    {
        std::future::ready(Err(http_client::Error::permanent(Multipart)))
    }

    fn send_streaming(
        &self,
        request: Request<Bytes>,
    ) -> impl Future<Output = http_client::Result<StreamingResponse>> + WasmCompatSend {
        self.streaming(request)
    }
}
