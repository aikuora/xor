//! Live text through PostgreSQL and the session stream: each piece of an answer's text reaches
//! every replica's listening connection with its project, session and session step before the
//! answer is durable, and the stream route, read over HTTP as an app reads it, sends the durable
//! events once each, in order, after `Last-Event-ID`, with the live text between them, until the
//! platform token that opened it expires, its person signs out or its app is removed, after which
//! it sends no live text either.

use std::time::Duration;

use axum::http::{HeaderMap, HeaderValue};
use link::{Link, StreamLimits, StreamRequest, Streamed};
use serde_json::{Value, json};
use sqlx::postgres::PgListener;
use tokio::net::TcpListener;

use crate::identity::tests::exchange::{APP, END_USER, basic, trading};
use crate::identity::tests::{Call, ISSUER, project};

use super::super::adapters::postgres::PIECES_CHANNEL;
use super::super::adapters::stream::STREAMS_PER_SESSION;
use super::{Agents, Reply, agents_platform, says};

const STREAM: &str = "/v1/projects/{project_id}/sessions/{session_id}/stream";

#[tokio::test]
async fn live_text_reaches_every_replica_with_its_session_step_through_notify_in_postgres() {
    let agents = agents_platform().await;
    let mut listener = PgListener::connect_with(&agents.platformed.database.app)
        .await
        .unwrap();
    listener.listen(PIECES_CHANNEL).await.unwrap();
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    let long = "é".repeat(3000);
    agents.script([Reply::Answer {
        pieces: vec!["Hel".to_owned(), "lo. ".to_owned(), long.clone()],
        choices: Vec::new(),
        finish: "stop",
    }]);
    agents.take().await;
    let whole = format!("Hello. {long}");
    let mut text = String::new();
    let mut pieces = 0;
    while text.len() < whole.len() {
        pieces += 1;
        let received = tokio::time::timeout(Duration::from_secs(5), listener.recv())
            .await
            .unwrap()
            .unwrap();
        assert!(received.payload().len() < 8000);
        let piece: Value = serde_json::from_str(received.payload()).unwrap();
        assert_eq!(piece["project_id"], agents.project());
        assert_eq!(piece["session_id"], session.as_str());
        assert_eq!(piece["session_step"], "t1/a1/1");
        text.push_str(piece["text"].as_str().unwrap());
    }
    assert_eq!(text, whole);
    assert!(pieces > 1, "a piece over 4 KiB was sent whole");
    let events = agents.events(&session).await;
    assert_eq!(events[1]["event"]["text"], text.as_str());
}

/// The platform API served on a free port, as `conductor serve` serves it: its base URL.
async fn served(agents: &Agents) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = agents.platformed.router.clone();
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{address}")
}

/// One frame of a session stream: its id, its event name, and its data.
#[derive(Debug)]
struct Frame {
    id: Option<i64>,
    event: Option<String>,
    data: Value,
}

/// A session stream read over HTTP, frame by frame.
struct Sse {
    streamed: Streamed,
    buffer: Vec<u8>,
}

/// Opens the stream of `session` of `project` at `base` with the platform token `token`, after
/// `last` when given.
async fn open(
    base: &str,
    (project, session, token): (&str, &str, &str),
    last: Option<i64>,
) -> Streamed {
    let mut headers = HeaderMap::new();
    let bearer = HeaderValue::from_str(&format!("Bearer {token}")).unwrap();
    headers.insert("authorization", bearer);
    if let Some(last) = last {
        headers.insert("last-event-id", HeaderValue::from(last));
    }
    let path = format!("/v1/projects/{project}/sessions/{session}/stream");
    let request = StreamRequest {
        method: "GET",
        path: &path,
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
    async fn open(base: &str, ids: (&str, &str, &str), last: Option<i64>) -> Self {
        let streamed = open(base, ids, last).await;
        assert_eq!(streamed.status, 200);
        assert_eq!(streamed.headers["content-type"], "text/event-stream");
        Self {
            streamed,
            buffer: Vec::new(),
        }
    }

    /// The next frame that is not a comment.
    async fn frame(&mut self) -> Frame {
        loop {
            match self.whole().map(|raw| parse(&raw)) {
                Some(Some(frame)) => return frame,
                Some(None) => {}
                None => {
                    let piece = self.streamed.next().await.unwrap().unwrap();
                    self.buffer.extend_from_slice(&piece);
                }
            }
        }
    }

    /// The first whole frame in the buffer, taken out of it.
    fn whole(&mut self) -> Option<String> {
        let end = self.buffer.windows(2).position(|pair| pair == b"\n\n")?;
        let raw: Vec<u8> = self.buffer.drain(..end + 2).collect();
        Some(String::from_utf8(raw).unwrap())
    }

    /// The durable frames up to the one of `seq`, as their ids, and the live text between them.
    async fn until(&mut self, seq: i64) -> (Vec<i64>, String) {
        let (mut ids, mut text) = (Vec::new(), String::new());
        while ids.last().is_none_or(|last| *last < seq) {
            let frame = self.frame().await;
            match frame.id {
                Some(id) => ids.push(id),
                None => text.push_str(frame.data["text"].as_str().unwrap()),
            }
        }
        (ids, text)
    }

    /// The ids of the durable frames sent until the stream ends, and the live text among them.
    async fn rest(&mut self) -> (Vec<i64>, String) {
        let (mut ids, mut text) = (Vec::new(), String::new());
        loop {
            let frames: Vec<Frame> = std::iter::from_fn(|| self.whole())
                .filter_map(|raw| parse(&raw))
                .collect();
            for frame in frames {
                match frame.id {
                    Some(id) => ids.push(id),
                    None => text.push_str(frame.data["text"].as_str().unwrap()),
                }
            }
            match self.streamed.next().await {
                Ok(Some(piece)) => self.buffer.extend_from_slice(&piece),
                _ => return (ids, text),
            }
        }
    }
}

/// The frame `raw` holds, `None` for a comment.
fn parse(raw: &str) -> Option<Frame> {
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

#[tokio::test]
async fn a_stream_sends_live_text_while_the_model_holds_the_rest_then_the_durable_answer_in_postgres()
 {
    let agents = agents_platform().await;
    let base = served(&agents).await;
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    let token = agents.token().await;
    let mut sse = Sse::open(&base, (agents.project(), &session, &token), None).await;
    let message = sse.frame().await;
    assert_eq!(message.id, Some(1));
    assert_eq!(message.data["event"]["type"], "message");
    agents.script([Reply::Hold {
        pieces: vec!["Hel".to_owned(), "lo".to_owned()],
    }]);
    agents.take().await;
    let live = sse.frame().await;
    assert_eq!((live.id, live.event.as_deref()), (None, Some("text")));
    assert_eq!(
        live.data,
        json!({"session_step": "t1/a1/1", "text": "Hello"})
    );
    assert_eq!(agents.kinds(&session).await, ["message"]);
    agents.answer_held("Hello, you.").await;
    agents.take().await;
    let answer = sse.frame().await;
    assert_eq!(answer.id, Some(2));
    assert_eq!(
        answer.data["event"],
        json!({"type": "answer", "text": "Hello, you.", "finish": "stop"})
    );
    assert_eq!(sse.frame().await.data["event"]["reason"], "answered");
}

#[tokio::test]
async fn a_stream_reopened_after_an_event_gets_every_later_event_in_order_once_in_postgres() {
    let agents = agents_platform().await;
    let base = served(&agents).await;
    let session = agents.session().await;
    agents.say(&session, "One.").await;
    agents.script([says("First.")]);
    agents.take().await;
    let token = agents.token().await;
    let ids = (agents.project(), session.as_str(), token.as_str());
    let mut sse = Sse::open(&base, ids, Some(1)).await;
    agents.say(&session, "Two.").await;
    agents.script([says("Second.")]);
    agents.take().await;
    let (seen, text) = sse.until(6).await;
    assert_eq!(seen, [2, 3, 4, 5, 6]);
    assert_eq!(text, "Second.");
    let mut whole = Sse::open(&base, ids, None).await;
    assert_eq!(whole.until(6).await.0, [1, 2, 3, 4, 5, 6]);
}

#[tokio::test]
async fn a_ninth_stream_of_a_session_is_refused_until_one_closes_in_postgres() {
    let agents = agents_platform().await;
    let base = served(&agents).await;
    let session = agents.session().await;
    let token = agents.token().await;
    let ids = (agents.project(), session.as_str(), token.as_str());
    let mut open_streams = Vec::new();
    for _ in 0..STREAMS_PER_SESSION {
        open_streams.push(Sse::open(&base, ids, None).await);
    }
    let call = Call::new("GET", STREAM, &[agents.project(), &session]).with_token(&token);
    assert_eq!(agents.platformed.send(call).await.status, 429);
    let other = agents.session().await;
    let elsewhere = Sse::open(&base, (agents.project(), &other, &token), None).await;
    drop(open_streams.pop());
    let mut status = 429;
    for _ in 0..100 {
        status = open(&base, ids, None).await.status;
        if status == 200 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    assert_eq!(status, 200, "a closed stream kept its slot");
    drop(elsewhere);
}

#[tokio::test]
async fn a_stream_of_another_projects_session_is_not_found_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    let token = agents.token().await;
    let platformed = &agents.platformed;
    let (other, _) = project(&platformed.router, &platformed.operator, "other-notes").await;
    let theirs = platformed
        .end_user_in(&other, ("other-web", END_USER))
        .await;
    let call = Call::new("GET", STREAM, &[&other, &session]).with_token(&theirs);
    assert_eq!(platformed.send(call).await.status, 404);
    let call = Call::new("GET", STREAM, &[&other, &session]).with_token(&token);
    assert_eq!(platformed.send(call).await.status, 401);
    let missing = super::new_id(platformed).await;
    let call = Call::new("GET", STREAM, &[agents.project(), &missing]).with_token(&token);
    assert_eq!(platformed.send(call).await.status, 404);
    let mut headers = HeaderMap::new();
    headers.insert("last-event-id", HeaderValue::from_static("x"));
    let bearer = HeaderValue::from_str(&format!("Bearer {token}")).unwrap();
    headers.insert("authorization", bearer);
    let base = served(&agents).await;
    let link = Link::new(&base).unwrap();
    let path = format!(
        "/v1/projects/{}/sessions/{session}/stream",
        agents.project()
    );
    let request = StreamRequest {
        method: "GET",
        path: &path,
        headers,
        body: Vec::new(),
    };
    let limits = StreamLimits {
        bytes: 1 << 16,
        total: Duration::from_secs(10),
        silence: Duration::from_secs(10),
    };
    assert_eq!(
        link.send_streaming(request, limits).await.unwrap().status,
        400
    );
}

/// A stream of a session with one message, opened with `token`, which read that message.
async fn reading(agents: &Agents, base: &str, token: &str) -> (String, Sse) {
    let session = agents.session().await;
    agents.say(&session, "Hi.").await;
    let mut sse = Sse::open(base, (agents.project(), &session, token), None).await;
    assert_eq!(sse.frame().await.id, Some(1));
    (session, sse)
}

#[tokio::test]
async fn a_stream_closes_once_its_person_signs_out_in_postgres() {
    let agents = agents_platform().await;
    let base = served(&agents).await;
    let token = agents.token().await;
    let (session, mut sse) = reading(&agents, &base, &token).await;
    let revoked = agents.platformed.revoke_token(&token).await;
    assert_eq!(revoked.status, 200);
    agents.script([says("Hello.")]);
    agents.take().await;
    assert_eq!(sse.rest().await, (Vec::new(), String::new()));
    let ids = (agents.project(), session.as_str(), token.as_str());
    assert_eq!(open(&base, ids, None).await.status, 401);
}

/// Publishes `text` as a live piece of `session`, as a turn's attempt does.
async fn published(agents: &Agents, session: &str, text: &str) {
    let piece = json!({"project_id": agents.project(), "session_id": session,
        "session_step": "t1/a1/1", "text": text});
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(PIECES_CHANNEL)
        .bind(piece.to_string())
        .execute(&agents.platformed.database.app)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_stream_sends_no_live_text_once_its_person_signs_out_however_many_pieces_come_in_postgres()
 {
    let agents = agents_platform().await;
    let base = served(&agents).await;
    let token = agents.token().await;
    let (session, mut sse) = reading(&agents, &base, &token).await;
    published(&agents, &session, "Hel").await;
    let before = sse.frame().await;
    assert_eq!(before.event.as_deref(), Some("text"));
    assert_eq!(before.data["text"], "Hel");
    assert_eq!(agents.platformed.revoke_token(&token).await.status, 200);
    for _ in 0..3 {
        published(&agents, &session, "lo.").await;
    }
    let ended = tokio::time::timeout(Duration::from_secs(5), sse.rest()).await;
    assert_eq!(
        ended.ok(),
        Some((Vec::new(), String::new())),
        "a live piece was sent once the token no longer counted"
    );
}

#[tokio::test]
async fn a_stream_closes_once_its_app_is_removed_and_stays_closed_once_it_is_added_again_in_postgres()
 {
    let agents = agents_platform().await;
    let base = served(&agents).await;
    let token = agents.token().await;
    let (session, mut sse) = reading(&agents, &base, &token).await;
    let app = json!({"issuer": ISSUER, "client_id": APP});
    let platformed = &agents.platformed;
    let removing = json!({"kind": "remove_app", "app": app});
    let removed = platformed
        .act(&agents.admin, &removing, |_| json!({}))
        .await;
    assert_eq!(removed.status, 200);
    agents.script([says("Hello.")]);
    agents.take().await;
    assert_eq!(sse.rest().await, (Vec::new(), String::new()));
    let adding = json!({"kind": "add_app", "app": app});
    let added = platformed.act(&agents.admin, &adding, |_| json!({})).await;
    assert_eq!(added.status, 200);
    let ids = (agents.project(), session.as_str(), token.as_str());
    assert_eq!(open(&base, ids, None).await.status, 401);
    let secret = added.json()["secret"].as_str().unwrap().to_owned();
    let id_token = platformed.key.sign(&platformed.id_claims(END_USER).await);
    let traded = platformed
        .exchange_in(
            agents.project(),
            Some(basic(APP, &secret)),
            trading(&id_token),
        )
        .await;
    let fresh = traded.json()["access_token"].as_str().unwrap().to_owned();
    let mut again = Sse::open(&base, (agents.project(), &session, &fresh), Some(1)).await;
    assert_eq!(again.until(2).await.0, [2]);
}

#[tokio::test]
async fn a_stream_ends_once_the_platform_token_that_opened_it_expires_in_postgres() {
    let agents = agents_platform().await;
    let base = served(&agents).await;
    let session = agents.session().await;
    let platformed = &agents.platformed;
    let mut claims = platformed.id_claims(END_USER).await;
    claims["exp"] = json!(claims["iat"].as_i64().unwrap() + 3);
    let traded = platformed.trade(&platformed.key.sign(&claims)).await;
    let brief = traded.json()["access_token"].as_str().unwrap().to_owned();
    let mut sse = Sse::open(&base, (agents.project(), &session, &brief), None).await;
    let ended = tokio::time::timeout(Duration::from_secs(10), sse.rest()).await;
    assert_eq!(
        ended.ok(),
        Some((Vec::new(), String::new())),
        "the stream outlived its token"
    );
}
