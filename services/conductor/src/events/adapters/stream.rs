//! The events API's streams, as `text/event-stream`: each event with `id: <position>`, or `id:
//! <seq>` for one project's, from after `Last-Event-ID`. Each replica listens on one connection for
//! the writer's commits and wakes every open stream, which reads what it has not sent from the
//! database, so one opened before reading what is kept misses none and sends none twice, and reads
//! again at each quiet comment in case a commit was told while that connection came back.

use std::collections::VecDeque;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::Response;
use futures_util::stream;
use sqlx::PgPool;
use tokio::sync::mpsc::Receiver;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::database::StoreError;
use crate::http::{PlatformError, internal, platform_error};
use crate::platform::Platform;
use crate::streams::{
    Listening, Open, PAGE, QUIET, QUIET_COMMENT, Slot, event_stream, frame, last_event_id,
};
use crate::tenancy::{operated_by, operating};

use super::super::application::read_feed;
use super::super::domain::{Read, Reader};
use super::http::{GoneBody, gone};
use super::postgres::{FEED_CHANNEL, PgEvents};

/// Each operator's open streams, by its id, each told only that the feed moved.
type Streams = Open<String, ()>;

struct Inner {
    pool: PgPool,
    open: Arc<Streams>,
    listening: Listening,
}

/// The open streams of a replica, and its one listening connection, opened with the first stream.
#[derive(Clone)]
pub struct Feeds {
    inner: Arc<Inner>,
}

impl Feeds {
    pub fn new(pool: PgPool) -> Self {
        Self {
            inner: Arc::new(Inner {
                pool,
                open: Open::new(),
                listening: Listening::default(),
            }),
        }
    }

    /// Opens the listening connection, once, before a stream reads anything kept.
    async fn listening(&self) -> Result<(), StoreError> {
        let open = Arc::clone(&self.inner.open);
        let hear = move |_: &str, _: &str| open.tell_all(&());
        self.inner
            .listening
            .start(&self.inner.pool, &[FEED_CHANNEL], hear)
            .await
    }
}

/// One open stream: whose events it reads, the cursor of the last one sent, whether more were
/// kept after it than one read takes, and what it has yet to send.
struct Streaming {
    events: PgEvents,
    reader: Reader,
    last: Option<i64>,
    behind: bool,
    pending: VecDeque<String>,
    signals: Receiver<()>,
    _slot: Slot<String, ()>,
}

impl Streaming {
    /// Queues the events kept after the last one sent, one read's worth: what retention left of
    /// them, or that it passed the cursor.
    async fn read(&mut self) -> Result<Read, StoreError> {
        let read = read_feed(&self.events, &self.reader, (self.last, PAGE)).await?;
        if let Read::Page { events, next } = &read {
            self.behind = events.len() == PAGE as usize;
            for (at, event) in events {
                let data = serde_json::to_string(event).unwrap_or_default();
                self.pending.push_back(frame(*at, &data));
            }
            self.last = Some(*next);
        }
        Ok(read)
    }

    /// Waits until the feed moves, taking every signal already sent, or until the stream was
    /// quiet long enough to send a comment; false once the stream ends.
    async fn woken(&mut self) -> bool {
        match tokio::time::timeout(QUIET, self.signals.recv()).await {
            Ok(Some(())) => {
                while self.signals.try_recv().is_ok() {}
                true
            }
            Ok(None) => false,
            Err(_) => {
                self.pending.push_back(QUIET_COMMENT.to_owned());
                true
            }
        }
    }

    /// The next frame to send, or `None` once the stream ends: when the events cannot be read, or
    /// retention passed what it sent.
    async fn next(&mut self) -> Option<String> {
        while self.pending.is_empty() {
            if !self.behind && !self.woken().await {
                return None;
            }
            if !matches!(self.read().await, Ok(Read::Page { .. })) {
                return None;
            }
        }
        self.pending.pop_front()
    }
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new()
        .routes(routes!(stream_handler))
        .routes(routes!(project_stream_handler))
}

/// Streams what `reader` reads, from after `Last-Event-ID` when `headers` name one.
async fn streamed(platform: Platform, reader: Reader, headers: &HeaderMap) -> Response {
    let Ok(last) = last_event_id(headers) else {
        return platform_error(StatusCode::BAD_REQUEST, "`Last-Event-ID` is not a cursor");
    };
    if platform.feeds.listening().await.is_err() {
        return internal();
    }
    let open = &platform.feeds.inner.open;
    let Some((slot, signals)) = open.take(reader.operator().to_string()) else {
        return platform_error(
            StatusCode::TOO_MANY_REQUESTS,
            "too many streams of this operator",
        );
    };
    let mut streaming = Streaming {
        events: platform.events.clone(),
        reader,
        last,
        behind: false,
        pending: VecDeque::new(),
        signals,
        _slot: slot,
    };
    match streaming.read().await {
        Ok(Read::Page { .. }) => {}
        Ok(Read::Gone { oldest }) => return gone(oldest),
        Err(_) => return internal(),
    }
    let frames = stream::unfold(streaming, |mut streaming| async move {
        let frame = streaming.next().await?;
        Some((frame, streaming))
    });
    event_stream(frames)
}

/// Streams the events of every project the operator runs, each with `id: <position>` and the
/// event as `data`, from after `Last-Event-ID`, or from the oldest event kept without it. A quiet
/// stream sends a comment every 15 seconds. The stream ends once retention passes what it sent; it
/// is opened again after `Last-Event-ID`, which then answers `410` with the oldest kept.
#[utoipa::path(
    get,
    path = "/v1/events/stream",
    operation_id = "streamEvents",
    params(
        ("Last-Event-ID" = Option<i64>, Header, description = "The position of the last event read; the stream starts after it."),
    ),
    security(("operator" = [])),
    responses(
        (status = 200, description = "The stream, until the client goes away.", content_type = "text/event-stream", body = String),
        (status = 400, description = "`Last-Event-ID` is not a position.", body = PlatformError),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 410, description = "`Last-Event-ID` is below the highest position retention deleted.", body = GoneBody),
        (status = 429, description = "The operator has 8 streams open on this replica.", body = PlatformError),
    ),
)]
async fn stream_handler(State(platform): State<Platform>, headers: HeaderMap) -> Response {
    match operating(&platform, &headers).await {
        Ok(operator) => streamed(platform, Reader::Engine(operator), &headers).await,
        Err(refused) => refused,
    }
}

/// Streams the events of a project the operator runs, each with `id: <seq>` and the event as
/// `data`, as the operator's stream does; its streams count among the operator's.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/events/stream",
    operation_id = "streamProjectEvents",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("Last-Event-ID" = Option<i64>, Header, description = "The `seq` of the last event read; the stream starts after it."),
    ),
    security(("operator" = [])),
    responses(
        (status = 200, description = "The stream, until the client goes away.", content_type = "text/event-stream", body = String),
        (status = 400, description = "`Last-Event-ID` is not a `seq`.", body = PlatformError),
        (status = 401, description = "No valid operator credential.", body = PlatformError),
        (status = 404, description = "No such project of this operator.", body = PlatformError),
        (status = 410, description = "`Last-Event-ID` is below the highest `seq` retention deleted in the project.", body = GoneBody),
        (status = 429, description = "The operator has 8 streams open on this replica.", body = PlatformError),
    ),
)]
async fn project_stream_handler(
    State(platform): State<Platform>,
    headers: HeaderMap,
    Path(project): Path<String>,
) -> Response {
    match operated_by(&platform, &headers, &project).await {
        Ok((operator, project)) => {
            streamed(platform, Reader::Project(operator, project), &headers).await
        }
        Err(refused) => refused,
    }
}
