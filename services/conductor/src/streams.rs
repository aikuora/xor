//! What conductor's server-sent streams share: how many one reader keeps open on a replica, how
//! often a quiet one sends a comment, `Last-Event-ID`, the open streams of each reader with where
//! each is told, the one connection a replica listens on for what wakes them, and the answer that
//! streams their frames. Each stream reads what it has not sent from the database, so a stream
//! told before it read what is kept misses nothing and sends nothing twice.

use std::collections::HashMap;
use std::convert::Infallible;
use std::hash::Hash;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::Body;
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use futures_util::{Stream, StreamExt};
use sqlx::PgPool;
use sqlx::postgres::PgListener;
use tokio::sync::mpsc::{self, Receiver, Sender};

use crate::database::StoreError;

/// The most streams one reader has open on a replica; one more is refused.
pub const STREAMS_MAX: usize = 8;
/// How many signals a stream holds before it is let go as too slow, to reconnect from its last
/// event.
const SIGNALS_HELD: usize = 1024;
/// How often a quiet stream sends a comment to keep its connection, and reads what was kept
/// meanwhile in case a signal was lost while the listening connection came back.
pub const QUIET: Duration = Duration::from_secs(15);
/// The events a stream reads at once.
pub const PAGE: u32 = 500;
/// How long the listening connection waits before it is opened again after it failed.
const RELISTEN: Duration = Duration::from_secs(1);
const LAST_EVENT_ID: &str = "last-event-id";
/// What a quiet stream sends.
pub const QUIET_COMMENT: &str = ": quiet\n\n";

/// A `Last-Event-ID` that names no event.
#[derive(Debug)]
pub struct NotAnEvent;

/// The number `Last-Event-ID` names, `None` without one.
pub fn last_event_id(headers: &HeaderMap) -> Result<Option<i64>, NotAnEvent> {
    let Some(value) = headers.get(LAST_EVENT_ID) else {
        return Ok(None);
    };
    let number: i64 = value
        .to_str()
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .ok_or(NotAnEvent)?;
    if number < 0 {
        return Err(NotAnEvent);
    }
    Ok(Some(number))
}

/// A frame of a durable event: its id, then its data on one line.
pub fn frame(id: i64, data: &str) -> String {
    format!("id: {id}\ndata: {data}\n\n")
}

/// A reader's open streams, by their ids, with where each is told.
type Told<S> = Vec<(u64, Sender<S>)>;

/// Each reader's open streams on this replica.
pub struct Open<K, S> {
    streams: Mutex<HashMap<K, Told<S>>>,
    next: AtomicU64,
}

/// An open stream's place among its reader's, given back when the stream ends.
pub struct Slot<K: Eq + Hash, S> {
    open: Arc<Open<K, S>>,
    key: K,
    id: u64,
}

impl<K: Eq + Hash, S> Drop for Slot<K, S> {
    fn drop(&mut self) {
        let mut streams = self.open.streams();
        if let Some(open) = streams.get_mut(&self.key) {
            open.retain(|(id, _)| *id != self.id);
            if open.is_empty() {
                streams.remove(&self.key);
            }
        }
    }
}

impl<K: Eq + Hash, S> Open<K, S> {
    fn streams(&self) -> MutexGuard<'_, HashMap<K, Told<S>>> {
        self.streams.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<K: Eq + Hash + Clone, S: Clone> Open<K, S> {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            streams: Mutex::new(HashMap::new()),
            next: AtomicU64::new(0),
        })
    }

    /// A place for one more stream of `key`, and where it is told, unless `key` has
    /// `STREAMS_MAX` open.
    pub fn take(self: &Arc<Self>, key: K) -> Option<(Slot<K, S>, Receiver<S>)> {
        let mut streams = self.streams();
        let open = streams.entry(key.clone()).or_default();
        if open.len() >= STREAMS_MAX {
            return None;
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = mpsc::channel(SIGNALS_HELD);
        open.push((id, sender));
        let slot = Slot {
            open: Arc::clone(self),
            key,
            id,
        };
        Some((slot, receiver))
    }

    /// Tells each open stream of `key`; one too slow to take it is let go.
    pub fn tell(&self, key: &K, signal: &S) {
        if let Some(open) = self.streams().get_mut(key) {
            open.retain(|(_, sender)| sender.try_send(signal.clone()).is_ok());
        }
    }

    /// Tells every open stream, each reader's; one too slow to take it is let go.
    pub fn tell_all(&self, signal: &S) {
        for open in self.streams().values_mut() {
            open.retain(|(_, sender)| sender.try_send(signal.clone()).is_ok());
        }
    }
}

/// A replica's one listening connection for some channels, opened with its first stream.
#[derive(Default)]
pub struct Listening {
    started: tokio::sync::Mutex<bool>,
}

impl Listening {
    /// Opens the listening connection on `channels`, once, which hands what it hears to `hear`
    /// until the process stops; a stream starts it before it reads anything kept.
    pub async fn start(
        &self,
        pool: &PgPool,
        channels: &[&str],
        hear: impl Fn(&str, &str) + Send + 'static,
    ) -> Result<(), StoreError> {
        let mut started = self.started.lock().await;
        if !*started {
            let mut listener = PgListener::connect_with(pool).await?;
            listener.listen_all(channels.iter().copied()).await?;
            tokio::spawn(listen(listener, hear));
            *started = true;
        }
        Ok(())
    }
}

/// Hands what `listener` hears to `hear` until the process stops.
async fn listen(mut listener: PgListener, hear: impl Fn(&str, &str)) {
    loop {
        match listener.recv().await {
            Ok(told) => hear(told.channel(), told.payload()),
            Err(_) => tokio::time::sleep(RELISTEN).await,
        }
    }
}

/// The answer that streams `frames` as `text/event-stream`, never kept by a cache.
pub fn event_stream(frames: impl Stream<Item = String> + Send + 'static) -> Response {
    let headers = [
        (header::CONTENT_TYPE, "text/event-stream"),
        (header::CACHE_CONTROL, "no-store"),
    ];
    let body = Body::from_stream(frames.map(Ok::<_, Infallible>));
    (headers, body).into_response()
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderMap, HeaderValue};

    use super::{Open, STREAMS_MAX, last_event_id};

    #[test]
    fn a_last_event_id_is_a_number_from_zero_or_absent() {
        let mut headers = HeaderMap::new();
        assert_eq!(last_event_id(&headers).unwrap(), None);
        headers.insert("last-event-id", HeaderValue::from_static(" 41 "));
        assert_eq!(last_event_id(&headers).unwrap(), Some(41));
        for wrong in ["-1", "x", ""] {
            headers.insert("last-event-id", HeaderValue::from_static(wrong));
            assert!(last_event_id(&headers).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_reader_keeps_at_most_its_streams_and_gets_back_each_one_that_ends() {
        let open = Open::<&str, u8>::new();
        let mut taken: Vec<_> = (0..STREAMS_MAX)
            .map(|_| open.take("reader").unwrap())
            .collect();
        assert!(open.take("reader").is_none());
        let (_other, mut told) = open.take("another").unwrap();
        drop(taken.pop());
        assert!(open.take("reader").is_some());
        open.tell(&"another", &7);
        assert_eq!(told.try_recv().unwrap(), 7);
        open.tell(&"reader", &8);
        assert!(told.try_recv().is_err());
        open.tell_all(&9);
        assert_eq!(told.try_recv().unwrap(), 9);
    }
}

#[cfg(test)]
pub mod testing;
