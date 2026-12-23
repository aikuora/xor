//! The platform API's session stream, as `text/event-stream`: each durable event with `id:
//! <seq>`, from after `Last-Event-ID`, and the live `text` pieces of its answers, with no id. Each
//! replica listens on one connection for pieces and kept events and hands each to the open streams
//! of its session; a stream reads the events it has not sent from the database, so one subscribed
//! before reading what is kept misses none and sends none twice. Each batch it reads checks again,
//! in its own transaction, that the platform token that opened it still counts, as does a live
//! piece once 15 seconds passed since, however busy the stream, so a sign-out or the app's removal
//! ends it, as does the token's expiry.

use std::collections::{HashMap, VecDeque};
use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use tokio::sync::mpsc::{self, Receiver, Sender};
use tokio::time::Instant;
use tokio::time::error::Elapsed;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::database::{StoreError, Work};
use crate::http::{PlatformError, internal, platform_error};
use crate::identity::{Bearer, EndUser, token_counts};
use crate::ids::{AgentSessionId, ProjectId};
use crate::platform::Platform;

use super::super::domain::Kept;
use super::http::{INVALID, event_body, found, not_theirs, refused};
use super::postgres::{EVENTS_CHANNEL, PIECES_CHANNEL, events_in};

/// Why a stream was refused when the session has as many streams open as it may, as the record
/// keeps it.
const TOO_MANY_STREAMS: &str = "too_many_streams";

/// The most streams one session has open on a replica; one more is refused.
pub const STREAMS_PER_SESSION: usize = 8;
/// How many signals a stream holds before it is let go as too slow, to reconnect from its last
/// event.
const SIGNALS_HELD: usize = 1024;
/// How often a quiet stream sends a comment to keep its connection, and reads the events kept
/// meanwhile in case a signal was lost while the listening connection came back.
const QUIET: Duration = Duration::from_secs(15);
/// The events read at once.
const EVENTS_PAGE: u32 = 500;
/// How long the listening connection waits before it is opened again after it failed.
const RELISTEN: Duration = Duration::from_secs(1);
const LAST_EVENT_ID: &str = "last-event-id";

/// What a stream is told, in the order it happened: a live piece of text, or that its session
/// kept the event of this sequence.
#[derive(Debug, Clone)]
enum Signal {
    Piece(LiveTextBody),
    Kept(i64),
}

/// A live piece of an answer's text, the `data` of an `event: text` frame, by the session step
/// whose attempt wrote it.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[schema(as = LiveText, examples(json!({"session_step": "t1/a1/1", "text": "I added "})))]
pub struct LiveTextBody {
    pub session_step: String,
    pub text: String,
}

type Key = (String, String);
/// Each session's open streams, by their ids, with where each is told.
type Open = HashMap<Key, Vec<(u64, Sender<Signal>)>>;

struct Inner {
    pool: PgPool,
    open: Mutex<Open>,
    next: AtomicU64,
    listening: tokio::sync::Mutex<bool>,
}

/// The open streams of a replica, and its one listening connection, opened with the first stream.
#[derive(Clone)]
pub struct Streams {
    inner: Arc<Inner>,
    /// How long after a check of its token a stream sends live pieces before it checks again:
    /// `QUIET`, which tests make nothing so each piece is checked.
    pub(crate) recheck: Duration,
}

/// An open stream's place among its session's, given back when the stream ends.
struct Slot {
    inner: Arc<Inner>,
    key: Key,
    id: u64,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.inner.remove(&self.key, self.id);
    }
}

impl Inner {
    fn open(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn remove(&self, key: &Key, id: u64) {
        let mut open = self.open();
        if let Some(streams) = open.get_mut(key) {
            streams.retain(|(open, _)| *open != id);
            if streams.is_empty() {
                open.remove(key);
            }
        }
    }

    /// Hands `payload` of `channel` to each open stream of its session; one too slow to take it
    /// is let go.
    fn hand_out(&self, channel: &str, payload: &str) {
        let Ok(told) = serde_json::from_str::<Value>(payload) else {
            return;
        };
        let key = (
            told["project_id"].as_str().unwrap_or_default().to_owned(),
            told["session_id"].as_str().unwrap_or_default().to_owned(),
        );
        let signal = if channel == PIECES_CHANNEL {
            match serde_json::from_value(told) {
                Ok(piece) => Signal::Piece(piece),
                Err(_) => return,
            }
        } else {
            match told["seq"].as_i64() {
                Some(seq) => Signal::Kept(seq),
                None => return,
            }
        };
        if let Some(streams) = self.open().get_mut(&key) {
            streams.retain(|(_, sender)| sender.try_send(signal.clone()).is_ok());
        }
    }
}

/// Hands out what the listening connection hears until the process stops.
async fn listen(inner: Arc<Inner>, mut listener: PgListener) {
    loop {
        match listener.recv().await {
            Ok(told) => inner.hand_out(told.channel(), told.payload()),
            Err(_) => tokio::time::sleep(RELISTEN).await,
        }
    }
}

impl Streams {
    pub fn new(pool: PgPool) -> Self {
        Self {
            inner: Arc::new(Inner {
                pool,
                open: Mutex::new(HashMap::new()),
                next: AtomicU64::new(0),
                listening: tokio::sync::Mutex::new(false),
            }),
            recheck: QUIET,
        }
    }

    /// Opens the listening connection, once, before a stream reads anything kept.
    async fn listening(&self) -> Result<(), StoreError> {
        let mut listening = self.inner.listening.lock().await;
        if !*listening {
            let mut listener = PgListener::connect_with(&self.inner.pool).await?;
            listener
                .listen_all([PIECES_CHANNEL, EVENTS_CHANNEL])
                .await?;
            tokio::spawn(listen(Arc::clone(&self.inner), listener));
            *listening = true;
        }
        Ok(())
    }

    /// A place for one more stream of `session`, unless it has `STREAMS_PER_SESSION` open.
    fn take(
        &self,
        project: &ProjectId,
        session: &AgentSessionId,
    ) -> Option<(Slot, Receiver<Signal>)> {
        let key = (project.to_string(), session.to_string());
        let mut open = self.inner.open();
        let streams = open.entry(key.clone()).or_default();
        if streams.len() >= STREAMS_PER_SESSION {
            return None;
        }
        let id = self.inner.next.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel(SIGNALS_HELD);
        streams.push((id, sender));
        let slot = Slot {
            inner: Arc::clone(&self.inner),
            key,
            id,
        };
        Some((slot, receiver))
    }
}

/// One open stream: what it reads from, the end user whose token opened it, when that token was
/// last checked and when it expires, the last event it sent, and what it has yet to send.
struct Streaming {
    platform: Platform,
    user: EndUser,
    checked: Instant,
    expires: Instant,
    session: AgentSessionId,
    last: i64,
    pending: VecDeque<String>,
    signals: Receiver<Signal>,
    _slot: Slot,
}

impl Streaming {
    /// The events after `page`'s sequence, at most its limit, read in one transaction that first
    /// checks the token still counts, and when it expires by the database's clock; `None` once it
    /// does not count, or they cannot be read.
    async fn batch(&mut self, page: (i64, u32)) -> Option<Vec<Kept>> {
        let mut work = Work::begin(&self.platform.agents.pool, &self.user.project)
            .await
            .ok()?;
        let checking = Instant::now();
        let remaining = token_counts(&self.platform, &self.user, &mut work)
            .await
            .ok()
            .flatten()?;
        (self.checked, self.expires) = (checking, checking + Duration::from_secs(remaining));
        let kept = events_in(&mut work, &self.session, page).await.ok()?;
        work.commit().await.ok()?;
        Some(kept)
    }

    /// Queues every event kept after the last one sent, up to the one of `until` when given, so
    /// no event goes ahead of a live piece written before it; false once they cannot be read, or
    /// the token that opened the stream no longer counts.
    async fn read_kept(&mut self, until: Option<i64>) -> bool {
        loop {
            let left = until.map_or(i64::from(EVENTS_PAGE), |until| until - self.last);
            if left <= 0 {
                return true;
            }
            let limit = u32::try_from(left).map_or(EVENTS_PAGE, |left| left.min(EVENTS_PAGE));
            let Some(kept) = self.batch((self.last, limit)).await else {
                return false;
            };
            let full = kept.len() == limit as usize;
            for kept in kept {
                self.last = kept.seq;
                let data = serde_json::to_string(&event_body(kept)).unwrap_or_default();
                self.pending
                    .push_back(format!("id: {}\ndata: {data}\n\n", self.last));
            }
            if !full {
                return true;
            }
        }
    }

    /// Queues what `signal` says, or what was kept meanwhile once the stream was quiet; false
    /// once the stream ends.
    async fn told(&mut self, signal: Result<Option<Signal>, Elapsed>) -> bool {
        match signal {
            Ok(Some(Signal::Piece(piece))) => {
                // A check due goes first, reading no event, so none goes ahead of the piece.
                let due = self.checked + self.platform.streams.recheck;
                if due <= Instant::now() && self.batch((self.last, 0)).await.is_none() {
                    return false;
                }
                let data = serde_json::to_string(&piece).unwrap_or_default();
                self.pending
                    .push_back(format!("event: text\ndata: {data}\n\n"));
                true
            }
            Ok(Some(Signal::Kept(seq))) => self.read_kept(Some(seq)).await,
            Ok(None) => false,
            Err(_) => {
                self.pending.push_back(": quiet\n\n".to_owned());
                self.read_kept(None).await
            }
        }
    }

    /// The next frame to send, or `None` once the stream ends, at the latest when the token that
    /// opened it expires. A stream with no check for `QUIET` sends a comment and checks, however
    /// many pieces came meanwhile.
    async fn next(&mut self) -> Option<String> {
        while self.pending.is_empty() {
            let due = self.checked + QUIET;
            let signal = tokio::time::timeout_at(due.min(self.expires), self.signals.recv()).await;
            if Instant::now() >= self.expires || !self.told(signal).await {
                return None;
            }
        }
        self.pending.pop_front()
    }
}

pub fn router() -> OpenApiRouter<Platform> {
    OpenApiRouter::new().routes(routes!(stream_handler))
}

/// The sequence `Last-Event-ID` names, 0 without one; `None` when it names none.
fn last_event(headers: &HeaderMap) -> Option<i64> {
    let Some(value) = headers.get(LAST_EVENT_ID) else {
        return Some(0);
    };
    let seq: i64 = value.to_str().ok()?.trim().parse().ok()?;
    (seq >= 0).then_some(seq)
}

/// Streams the durable events of a session of the token's person, each with `id: <seq>` and the
/// session event as `data`, from after `Last-Event-ID`, and the live text of its answers as
/// `event: text` frames with no id and a `LiveText` as `data`; a live piece belongs to its session
/// step's attempt, whose text an `attempt_dropped` event drops. A quiet stream sends a comment
/// every 15 seconds. The stream ends once the token expires, its person signs out or its app is
/// removed; the app opens it again with a fresh token after `Last-Event-ID`.
#[utoipa::path(
    get,
    path = "/v1/projects/{project_id}/sessions/{session_id}/stream",
    operation_id = "streamSession",
    params(
        ("project_id" = String, Path, format = "uuid"),
        ("session_id" = String, Path, format = "uuid"),
        ("Last-Event-ID" = Option<i64>, Header, description = "The sequence of the last event read; the stream starts after it."),
    ),
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The stream, until the client goes away or the token no longer counts.", content_type = "text/event-stream", body = String),
        (status = 400, description = "`Last-Event-ID` is not a sequence.", body = PlatformError),
        (status = 401, description = "No platform token of the project that counts, or console's cookie in its place.", body = PlatformError),
        (status = 404, description = "No such session of the token's person.", body = PlatformError),
        (status = 429, description = "The session has 8 streams open on this replica.", body = PlatformError),
    ),
)]
async fn stream_handler(
    State(platform): State<Platform>,
    Bearer(acting): Bearer,
    headers: HeaderMap,
    Path((_, session)): Path<(String, String)>,
) -> Response {
    let Ok(session) = AgentSessionId::parse(&session) else {
        return not_theirs(&platform, &acting).await;
    };
    let Some(last) = last_event(&headers) else {
        let invalid = platform_error(StatusCode::BAD_REQUEST, "`Last-Event-ID` is not a sequence");
        return refused(&platform, &acting, (INVALID, invalid)).await;
    };
    if let Err(not_found) = found(&platform, &acting, &session).await {
        return not_found;
    }
    if platform.streams.listening().await.is_err() {
        return internal();
    }
    let Some((slot, signals)) = platform.streams.take(&acting.user.project, &session) else {
        let many = platform_error(
            StatusCode::TOO_MANY_REQUESTS,
            "too many streams of this session",
        );
        return refused(&platform, &acting, (TOO_MANY_STREAMS, many)).await;
    };
    let mut streaming = Streaming {
        platform,
        user: acting.user,
        // The first batch, read before anything is sent, sets both.
        checked: Instant::now(),
        expires: Instant::now(),
        session,
        last,
        pending: VecDeque::new(),
        signals,
        _slot: slot,
    };
    if !streaming.read_kept(None).await {
        return internal();
    }
    let frames = stream::unfold(streaming, |mut streaming| async move {
        let frame = streaming.next().await?;
        Some((Ok::<_, Infallible>(frame), streaming))
    });
    let headers = [
        (header::CONTENT_TYPE, "text/event-stream"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    (headers, Body::from_stream(frames)).into_response()
}

#[cfg(test)]
mod tests {
    use crate::http::contract::round_trips;

    use super::LiveTextBody;

    #[test]
    fn a_live_piece_matches_the_platform_contract() {
        round_trips::<LiveTextBody>("external/platform.openapi.json", "LiveText");
    }
}
