//! The provider port, where `egress` reaches the provider as each kind, in plain HTTP. HTTP/1.1 is
//! written by hand, one request per connection, so an answer can stop at any byte: before the
//! first one, or after some pieces, without ending its chunked body, as a provider whose connection
//! fails.

use std::io;
use std::sync::Arc;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use crate::dialect::{self, Dialect, Frame};
use crate::script::{Answer, Models, Next, Received, Taken};

/// The longest head a request may have.
const MAX_HEAD: usize = 64 * 1024;

/// The longest body a request may have: more than `egress` ever sends.
const MAX_BODY: usize = 32 * 1024 * 1024;

/// Answers every connection on `listener`, each in a task of its own; a connection that fails
/// ends alone.
pub async fn serve(listener: TcpListener, models: Arc<Models>) {
    loop {
        let Ok((tcp, _)) = listener.accept().await else {
            continue;
        };
        let models = Arc::clone(&models);
        tokio::spawn(async move {
            // A client that goes away ends its own connection, and nothing else.
            let _ = answer(tcp, &models).await;
        });
    }
}

/// Reads one request from `stream`, records it for its model, and answers it as its script says.
async fn answer<S: AsyncRead + AsyncWrite + Unpin>(stream: S, models: &Models) -> io::Result<()> {
    let mut reader = BufReader::new(stream);
    let request = read_request(&mut reader).await?;
    let mut stream = reader.into_inner();
    let body: Value = serde_json::from_str(&request.body).unwrap_or(Value::Null);
    let Some((dialect, model)) = dialect::route(&request.path, &body) else {
        return write_json(&mut stream, (404, None), &serde_json::json!({})).await;
    };
    let taken = match models.receive(&model, request) {
        Next::Taken(taken) => *taken,
        Next::Unscripted => Taken {
            answer: dialect::unscripted(dialect, &body),
            release: None,
        },
        Next::Waits(waiting) => {
            let mut probe = [0_u8; 1];
            tokio::select! {
                answer = waiting => match answer {
                    Ok(answer) => models.taken(&model, answer),
                    // The provider stops: nothing more is scripted.
                    Err(_) => return Ok(()),
                },
                // A client that hangs up while it waits drops its claim with its connection, so
                // the next answer goes to the next request that waits, or to the queue.
                _ = stream.read(&mut probe) => return Ok(()),
            }
        }
    };
    respond(stream, dialect, &model, taken).await
}

/// Answers with `taken`'s answer in `dialect`: held, failed, dropped or streamed.
async fn respond<S: AsyncWrite + Unpin>(
    mut stream: S,
    dialect: Dialect,
    model: &str,
    taken: Taken,
) -> io::Result<()> {
    let Taken {
        answer,
        mut release,
    } = taken;
    if answer.hold {
        released(&mut release).await;
    }
    if let Some(fail) = answer.fail {
        let (status, body) = dialect::failure(dialect, fail);
        return write_json(&mut stream, (status, answer.retry_after), &body).await;
    }
    if let Some(raw) = &answer.raw {
        return write_raw(stream, raw, answer.repeat.unwrap_or(1)).await;
    }
    streamed(
        stream,
        dialect::frames(dialect, model, &answer),
        &answer,
        release,
    )
    .await
}

/// Streams `frames`, holding where `answer` says until released, and ending its body unless it
/// drops.
async fn streamed<S: AsyncWrite + Unpin>(
    mut stream: S,
    frames: Vec<Frame>,
    answer: &Answer,
    mut release: Option<tokio::sync::oneshot::Receiver<()>>,
) -> io::Result<()> {
    // A dropped answer ends after its last piece, or before its first byte when it has none.
    let Some(end) = sent(&frames, answer.drop) else {
        return Ok(());
    };
    stream.write_all(STREAM_HEAD.as_bytes()).await?;
    stream.flush().await?;
    let mut pieces = 0;
    for frame in &frames[..end] {
        if answer.hold_after == Some(pieces) {
            released(&mut release).await;
        }
        write_chunk(&mut stream, frame).await?;
        pieces += usize::from(frame.piece);
    }
    if answer.drop {
        // Dropped without its last chunk: the client reads a body cut short.
        return Ok(());
    }
    stream.write_all(b"0\r\n\r\n").await?;
    stream.flush().await?;
    stream.shutdown().await
}

/// How many of `frames` are sent: all, or up to the last piece when the answer drops, none when it
/// drops with no piece.
fn sent(frames: &[Frame], drop: bool) -> Option<usize> {
    if drop {
        frames
            .iter()
            .rposition(|frame| frame.piece)
            .map(|last| last + 1)
    } else {
        Some(frames.len())
    }
}

/// Waits until a test releases the answer, once: a release that already happened, or one whose
/// sender is gone, does not wait.
async fn released(release: &mut Option<tokio::sync::oneshot::Receiver<()>>) {
    if let Some(release) = release.take() {
        let _ = release.await;
    }
}

const STREAM_HEAD: &str = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
cache-control: no-cache\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n";

/// A streamed answer of `raw` sent `repeat` times, each a chunk of its own, then ended.
async fn write_raw<S: AsyncWrite + Unpin>(
    mut stream: S,
    raw: &str,
    repeat: usize,
) -> io::Result<()> {
    stream.write_all(STREAM_HEAD.as_bytes()).await?;
    let chunk = format!("{:x}\r\n{raw}\r\n", raw.len());
    for _ in 0..repeat {
        stream.write_all(chunk.as_bytes()).await?;
    }
    stream.write_all(b"0\r\n\r\n").await?;
    stream.flush().await?;
    stream.shutdown().await
}

async fn write_chunk<S: AsyncWrite + Unpin>(stream: &mut S, frame: &Frame) -> io::Result<()> {
    let chunk = format!("{:x}\r\n{}\r\n", frame.text.len(), frame.text);
    stream.write_all(chunk.as_bytes()).await?;
    stream.flush().await
}

/// A JSON answer of `status`, with a `Retry-After` of `retry_after` seconds when it has one.
async fn write_json<S: AsyncWrite + Unpin>(
    stream: &mut S,
    (status, retry_after): (u16, Option<u32>),
    body: &Value,
) -> io::Result<()> {
    let body = body.to_string();
    let wait =
        retry_after.map_or_else(String::new, |seconds| format!("retry-after: {seconds}\r\n"));
    let head = format!(
        "HTTP/1.1 {status} {}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\
{wait}connection: close\r\n\r\n",
        reason(status),
        body.len()
    );
    stream.write_all(head.as_bytes()).await?;
    stream.write_all(body.as_bytes()).await?;
    stream.flush().await?;
    stream.shutdown().await
}

/// The reason phrase of `status`, as HTTP names it; `Error` for a status it names none for.
fn reason(status: u16) -> &'static str {
    axum::http::StatusCode::from_u16(status)
        .ok()
        .and_then(|status| status.canonical_reason())
        .unwrap_or("Error")
}

/// One request: its line, its headers in order with their names in lowercase, and the body its
/// `content-length` says.
async fn read_request<R: AsyncRead + Unpin>(reader: &mut BufReader<R>) -> io::Result<Received> {
    let mut head = 0;
    let mut line = read_line(reader, &mut head).await?;
    let mut words = line.split_whitespace();
    let (Some(method), Some(path)) = (words.next(), words.next()) else {
        return Err(malformed("no request line"));
    };
    let (method, path) = (method.to_owned(), path.to_owned());
    let mut headers = Vec::new();
    loop {
        line = read_line(reader, &mut head).await?;
        if line.is_empty() {
            break;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| malformed("a header with no colon"))?;
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
    }
    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .map_or(Ok(0), |(_, value)| value.parse::<usize>())
        .map_err(|_| malformed("a content-length that is no number"))?;
    if length > MAX_BODY {
        return Err(malformed("a body over its limit"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).await?;
    Ok(Received {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

/// One line of the head, without its line break, counting it against the head's limit.
async fn read_line<R: AsyncRead + Unpin>(
    reader: &mut BufReader<R>,
    head: &mut usize,
) -> io::Result<String> {
    let mut line = Vec::new();
    let read = (&mut *reader)
        .take(u64::try_from(MAX_HEAD.saturating_sub(*head)).unwrap_or(0))
        .read_until(b'\n', &mut line)
        .await?;
    *head += read;
    if !line.ends_with(b"\n") {
        return Err(malformed("a head cut short or over its limit"));
    }
    let text = String::from_utf8_lossy(&line);
    Ok(text.trim_end_matches(['\r', '\n']).to_owned())
}

fn malformed(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader, duplex};

    use super::{answer, read_request};
    use crate::script::{Models, Script};

    const CALL: &str = "POST /v1/messages HTTP/1.1\r\nHost: model\r\n\
X-Api-Key: k\r\nX-Twice: 1\r\nx-twice: 2\r\nContent-Length: 14\r\n\r\n{\"model\": \"m\"}";

    #[tokio::test]
    async fn reads_the_line_the_headers_in_order_and_the_body() {
        let mut reader = BufReader::new(CALL.as_bytes());
        let request = read_request(&mut reader).await.unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.path, "/v1/messages");
        let names: Vec<&str> = request
            .headers
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(
            names,
            ["host", "x-api-key", "x-twice", "x-twice", "content-length"]
        );
        assert_eq!(request.body, "{\"model\": \"m\"}");
    }

    /// What the provider writes for `CALL`, with `script` for the model `m`.
    async fn answered(script: serde_json::Value) -> String {
        let models = Models::default();
        let script: Script = serde_json::from_value(serde_json::json!({
            "model": "m", "answers": [script],
        }))
        .unwrap();
        models.script(script);
        let (mut client, server) = duplex(1 << 20);
        client.write_all(CALL.as_bytes()).await.unwrap();
        let _ = answer(server, &models).await;
        let mut written = String::new();
        client.read_to_string(&mut written).await.unwrap();
        assert_eq!(models.received("m").len(), 1);
        written
    }

    #[tokio::test]
    async fn a_streamed_answer_is_chunked_and_ends_its_body() {
        let written = answered(serde_json::json!({"text": ["Hola"]})).await;
        assert!(written.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(written.contains("\"text\":\"Hola\""));
        assert!(
            written.ends_with(
                "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n\r\n0\r\n\r\n"
            )
        );
    }

    #[tokio::test]
    async fn a_dropped_answer_sends_its_pieces_and_never_ends_its_body() {
        let written = answered(serde_json::json!({"text": ["ho"], "drop": true})).await;
        assert!(written.contains("\"text\":\"ho\""));
        assert!(!written.contains("message_stop"));
        assert!(!written.ends_with("0\r\n\r\n"));
        assert_eq!(answered(serde_json::json!({"drop": true})).await, "");
    }

    #[tokio::test]
    async fn a_failure_is_its_status_its_body_and_the_wait_it_asks_for() {
        let written = answered(serde_json::json!({"fail": 503})).await;
        assert!(written.starts_with("HTTP/1.1 503 Service Unavailable\r\n"));
        assert!(written.contains("overloaded_error"));
        let limited = answered(serde_json::json!({"fail": 429, "retry_after": 7})).await;
        assert!(limited.contains("\r\nretry-after: 7\r\n"), "{limited}");
    }
}
