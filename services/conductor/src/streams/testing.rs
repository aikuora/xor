//! A server-sent stream read over HTTP, as a client reads it, frame by frame.

use std::time::Duration;

use axum::Router;
use axum::http::{HeaderMap, HeaderValue};
use link::{Link, StreamLimits, StreamRequest, Streamed};
use serde_json::Value;
use tokio::net::TcpListener;

/// `router` served on a free port, as `conductor serve` serves it: its base URL.
pub async fn served(router: Router) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{address}")
}

/// One frame of a stream: its id, its event name, and its data.
#[derive(Debug)]
pub struct Frame {
    pub id: Option<i64>,
    pub event: Option<String>,
    pub data: Value,
}

/// A stream read over HTTP, with what it sent that was not read yet.
pub struct Sse {
    pub streamed: Streamed,
    buffer: Vec<u8>,
}

/// Opens the stream at `path` of `base` with the bearer credential `bearer`, after `last` when
/// given.
pub async fn open(base: &str, (path, bearer): (&str, &str), last: Option<i64>) -> Streamed {
    let mut headers = HeaderMap::new();
    let bearer = HeaderValue::from_str(&format!("Bearer {bearer}")).unwrap();
    headers.insert("authorization", bearer);
    if let Some(last) = last {
        headers.insert("last-event-id", HeaderValue::from(last));
    }
    let request = StreamRequest {
        method: "GET",
        path,
        headers,
        body: Vec::new(),
    };
    let limits = StreamLimits {
        bytes: 1 << 20,
        total: Duration::from_secs(60),
        silence: Duration::from_secs(20),
    };
    let link = Link::new(base).unwrap();
    link.send_streaming(request, limits).await.unwrap()
}

impl Sse {
    pub async fn open(base: &str, at: (&str, &str), last: Option<i64>) -> Self {
        let streamed = open(base, at, last).await;
        assert_eq!(streamed.status, 200);
        assert_eq!(streamed.headers["content-type"], "text/event-stream");
        Self {
            streamed,
            buffer: Vec::new(),
        }
    }

    /// The next frame that is not a comment.
    pub async fn frame(&mut self) -> Frame {
        loop {
            let Some(raw) = self.whole() else {
                assert!(self.more().await, "the stream ended");
                continue;
            };
            if let Some(frame) = parse(&raw) {
                return frame;
            }
        }
    }

    /// The first whole frame in the buffer, taken out of it.
    pub fn whole(&mut self) -> Option<String> {
        let end = self.buffer.windows(2).position(|pair| pair == b"\n\n")?;
        let raw: Vec<u8> = self.buffer.drain(..end + 2).collect();
        Some(String::from_utf8(raw).unwrap())
    }

    /// Keeps what the stream sent next, false once it ended.
    pub async fn more(&mut self) -> bool {
        match self.streamed.next().await {
            Ok(Some(piece)) => {
                self.buffer.extend_from_slice(&piece);
                true
            }
            _ => false,
        }
    }
}

/// The frame `raw` holds, `None` for a comment.
pub fn parse(raw: &str) -> Option<Frame> {
    if raw.starts_with(':') {
        return None;
    }
    let mut frame = Frame {
        id: None,
        event: None,
        data: Value::Null,
    };
    for line in raw.lines().filter(|line| !line.is_empty()) {
        match line.split_once(": ") {
            Some(("id", id)) => frame.id = Some(id.parse().unwrap()),
            Some(("event", event)) => frame.event = Some(event.to_owned()),
            Some(("data", data)) => frame.data = serde_json::from_str(data).unwrap(),
            _ => panic!("an unexpected line: {line}"),
        }
    }
    Some(frame)
}
