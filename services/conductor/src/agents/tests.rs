//! The agent loop against conductor's own migrations in PostgreSQL 18, through its APIs as
//! `conductor serve` serves them: sessions and messages through the platform API, each call as the
//! end user whose platform token an app traded for, turns taken up
//! as a replica takes them, and a fake of `egress`'s model calls that records each call and its
//! outcome through the record-before-sending API and answers as the test's script says. The clock
//! never waits. Each attack the security zones name has its own test, named as what it defends.

mod attacks;
mod leases;
mod sessions;
mod stream;
mod trace;
mod turns;

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::body::{Body, to_bytes};
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tower::ServiceExt;

use crate::identity::tests::exchange::END_USER;
use crate::identity::tests::governed::ADMIN;
use crate::identity::tests::modelled::agents;
use crate::identity::tests::{Answer, Call, Platformed, platformed_with};
use crate::platform::Platform;
use crate::platform::testing::OUTBOUND_KEY;
use crate::record::ModelCallTime;
use crate::requests::Requests;
use crate::requests::testing::model_request;

use super::adapters::egress::EgressModels;
use super::application::{Loop, Taken, claim_turn, take_up};
use super::ports::{Clock, Held, TurnError};

const SESSIONS: &str = "/v1/projects/{project_id}/sessions";
const SESSION: &str = "/v1/projects/{project_id}/sessions/{session_id}";
const MESSAGES: &str = "/v1/projects/{project_id}/sessions/{session_id}/messages";
pub const EVENTS: &str = "/v1/projects/{project_id}/sessions/{session_id}/events";

/// What the fake of `egress` does with the next model call.
#[derive(Debug, Clone)]
pub enum Reply {
    /// Records it, then answers with these pieces of text and these choices, ending for `finish`.
    Answer {
        pieces: Vec<String>,
        choices: Vec<Value>,
        finish: &'static str,
    },
    /// Records it, then fails with `code` after these pieces, naming `retry_after`.
    Fail {
        pieces: Vec<String>,
        code: &'static str,
        retry_after: Option<u32>,
    },
    /// Records it and sends these pieces, then breaks without an outcome.
    Hold { pieces: Vec<String> },
    /// Cannot be reached.
    Unreachable,
    /// Asks the record for a model the newest version does not give the agent.
    Stale,
}

/// An answer of `text`, ending the turn.
pub fn says(text: &str) -> Reply {
    Reply::Answer {
        pieces: vec![text.to_owned()],
        choices: Vec::new(),
        finish: "stop",
    }
}

/// An answer that chooses each of `choices`, `(tool, input)`, in order.
pub fn chooses(choices: &[(&str, Value)]) -> Reply {
    Reply::Answer {
        pieces: Vec::new(),
        choices: choices
            .iter()
            .enumerate()
            .map(|(index, (tool, input))| json!({"id": format!("toolu_{index}"), "tool": tool, "input": input}))
            .collect(),
        finish: "tool_calls",
    }
}

/// A failure of `code` before any text.
pub fn fails(code: &'static str) -> Reply {
    Reply::Fail {
        pieces: Vec::new(),
        code,
        retry_after: None,
    }
}

#[derive(Default)]
struct Script {
    replies: VecDeque<Reply>,
    asked: Vec<Value>,
    /// The entry of the last call held without an outcome.
    held: Option<i64>,
}

/// The fake of `egress`'s model calls; its script, and conductor's internal API it records through.
#[derive(Clone, Default)]
pub struct FakeModels {
    script: Arc<Mutex<Script>>,
    internal: Arc<OnceLock<Router>>,
    /// conductor's request keys, which sign a call the fake changes as conductor would have.
    requests: Arc<OnceLock<Requests>>,
}

async fn send_internal(internal: &Router, path: &str, body: &Value) -> (u16, Value) {
    let request = Request::post(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let answer = internal.clone().oneshot(request).await.unwrap();
    let status = answer.status().as_u16();
    let bytes = to_bytes(answer.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

fn lines(lines: &[Value]) -> Response {
    let mut body = String::new();
    for line in lines {
        body.push_str(&line.to_string());
        body.push('\n');
    }
    (StatusCode::OK, body).into_response()
}

fn text_lines(pieces: &[String]) -> Vec<Value> {
    pieces
        .iter()
        .map(|text| json!({"text": {"text": text}}))
        .collect()
}

/// The outcome of `reply`, posted as `egress` posts it, and the lines it answers.
fn outcome(project: &Value, reply: Reply, entry: i64) -> (Option<Value>, Vec<Value>) {
    match reply {
        Reply::Answer {
            pieces,
            choices,
            finish,
        } => {
            let mut sent = text_lines(&pieces);
            sent.extend(choices.iter().map(|choice| json!({"choice": choice})));
            sent.push(json!({"end": {"entry_id": entry}}));
            let answered = json!({"answered": {
                "text": pieces.concat(), "choices": choices, "replay": {"blocks": []},
                "finish": finish, "usage": {"input_tokens": 100, "output_tokens": 10}
            }});
            (
                Some(json!({"project_id": project, "model_call": answered})),
                sent,
            )
        }
        Reply::Fail {
            pieces,
            code,
            retry_after,
        } => {
            let mut sent = text_lines(&pieces);
            sent.push(json!({"failed": {"code": code, "retry_after": retry_after}}));
            let failed = json!({"failed": {"code": code}});
            (
                Some(json!({"project_id": project, "model_call": failed})),
                sent,
            )
        }
        Reply::Hold { pieces } => (None, text_lines(&pieces)),
        Reply::Unreachable | Reply::Stale => (None, Vec::new()),
    }
}

async fn model_call(State(models): State<FakeModels>, Json(asked): Json<Value>) -> Response {
    let reply = {
        let mut script = models.script.lock().unwrap();
        script.asked.push(asked.clone());
        script.replies.pop_front().unwrap_or_else(|| says("Done."))
    };
    if matches!(reply, Reply::Unreachable) {
        return StatusCode::BAD_GATEWAY.into_response();
    }
    let internal = models.internal.get().unwrap();
    let mut record = json!({
        "project_id": asked["project_id"], "session_id": asked["session_id"],
        "session_step": asked["session_step"], "agent": asked["agent"],
        "provider": asked["provider"], "model": asked["model"], "request": asked["request"],
        "fingerprint": {"tools": "a".repeat(64), "instructions": "b".repeat(64),
                        "messages": ["c".repeat(64)]}
    });
    if matches!(reply, Reply::Stale) {
        record["model"] = json!("claude-opus-4-1");
        let requests = models.requests.get().unwrap();
        record["request"] = json!(model_request(requests, &record));
    }
    let (status, recorded) = send_internal(internal, "/internal/v1/model-calls", &record).await;
    if status != 201 {
        let status = StatusCode::from_u16(status).unwrap();
        return (status, Json(json!({"error": "refused"}))).into_response();
    }
    let entry = recorded["entry_id"].as_i64().unwrap();
    if matches!(reply, Reply::Hold { .. }) {
        models.script.lock().unwrap().held = Some(entry);
    }
    let (posted, sent) = outcome(&asked["project_id"], reply, entry);
    if let Some(posted) = posted {
        let path = format!("/internal/v1/records/{entry}/outcome");
        assert_eq!(send_internal(internal, &path, &posted).await.0, 201);
    }
    lines(&sent)
}

/// Serves the fake on a free port; its base URL.
async fn serve(models: FakeModels) -> String {
    let router = Router::new()
        .route("/v1/models/calls", post(model_call))
        .with_state(models);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, router).await });
    format!("http://{address}")
}

/// A clock that never waits, and keeps how long each wait would have been.
#[derive(Default)]
pub struct Instant(Mutex<Vec<u32>>);

impl Instant {
    pub fn slept(&self) -> Vec<u32> {
        self.0.lock().unwrap().clone()
    }
}

impl Clock for Instant {
    async fn sleep(&self, seconds: u32) {
        self.0.lock().unwrap().push(seconds);
    }
}

/// A project whose admin approved a version with `agents()`'s agents, entered both providers'
/// keys and `notes`' credential, with the fake of `egress`'s model calls.
pub struct Agents {
    pub platformed: Platformed,
    pub platform: Platform,
    pub models: FakeModels,
    pub clock: Instant,
    pub admin: String,
}

pub async fn agents_platform() -> Agents {
    let models = FakeModels::default();
    let base = serve(models.clone()).await;
    let mut kept = None;
    let platformed = platformed_with(|platform| {
        let mut streams = platform.streams.clone();
        streams.recheck = Duration::ZERO;
        let platform = Platform {
            models: EgressModels::new(
                crate::platform::testing::local(&base).with_key(OUTBOUND_KEY),
                ModelCallTime::default(),
                platform.requests.clone(),
            ),
            streams,
            ..platform
        };
        kept = Some(platform.clone());
        platform
    })
    .await;
    models
        .internal
        .set(platformed.internal.clone())
        .unwrap_or_default();
    models
        .requests
        .set(platformed.platform.requests.clone())
        .unwrap_or_default();
    let admin = platformed.admin(ADMIN).await;
    platformed.deploy(&agents()).await;
    assert_eq!(platformed.approve_newest(&admin).await.status, 200);
    for (name, kind) in [("anthropic", "anthropic"), ("openai", "openai")] {
        assert_eq!(platformed.enter_model(&admin, name, kind).await.status, 200);
    }
    assert_eq!(platformed.enter(&admin, "notes").await.status, 200);
    Agents {
        platformed,
        platform: kept.unwrap(),
        models,
        clock: Instant::default(),
        admin,
    }
}

impl Agents {
    pub fn project(&self) -> &str {
        &self.platformed.project
    }

    /// The next model calls are answered as `replies` say, in order.
    pub fn script(&self, replies: impl IntoIterator<Item = Reply>) {
        self.models.script.lock().unwrap().replies.extend(replies);
    }

    /// Every model call `egress` was asked for, in order.
    pub fn asked(&self) -> Vec<Value> {
        self.models.script.lock().unwrap().asked.clone()
    }

    /// The platform token of `END_USER`, who every test's sessions belong to unless it names
    /// another.
    pub async fn token(&self) -> String {
        self.platformed.end_user(END_USER).await
    }

    pub async fn open(&self, agent: &str) -> Answer {
        self.open_as(&self.token().await, agent).await
    }

    /// Opens a session with `agent` as the end user whose platform token is `token`.
    pub async fn open_as(&self, token: &str, agent: &str) -> Answer {
        let call = Call::new("POST", SESSIONS, &[self.project()]).with_token(token);
        self.platformed
            .send(call.json(&json!({"agent": agent})))
            .await
    }

    /// A session with `assistant`: its id.
    pub async fn session(&self) -> String {
        let opened = self.open("assistant").await;
        assert_eq!(opened.status, 201);
        opened.json()["id"].as_str().unwrap().to_owned()
    }

    pub async fn read(&self, session: &str) -> Value {
        self.read_as(&self.token().await, session).await.json()
    }

    /// Reads `session` as the end user whose platform token is `token`.
    pub async fn read_as(&self, token: &str, session: &str) -> Answer {
        let call = Call::new("GET", SESSION, &[self.project(), session]).with_token(token);
        self.platformed.send(call).await
    }

    pub async fn message(&self, session: &str, id: &str, text: &str) -> Answer {
        self.message_as(&self.token().await, session, (id, text))
            .await
    }

    /// Sends the message `(id, text)` to `session` as the end user whose platform token is `token`.
    pub async fn message_as(&self, token: &str, session: &str, (id, text): (&str, &str)) -> Answer {
        let call = Call::new("POST", MESSAGES, &[self.project(), session]).with_token(token);
        let body = json!({"id": id, "text": text});
        self.platformed.send(call.json(&body)).await
    }

    /// Sends a new message, kept.
    pub async fn say(&self, session: &str, text: &str) -> i64 {
        let id = new_id(&self.platformed).await;
        let sent = self.message(session, &id, text).await;
        assert_eq!(sent.status, 202, "{}", String::from_utf8_lossy(&sent.body));
        sent.json()["seq"].as_i64().unwrap()
    }

    pub async fn events_page(&self, session: &str, query: &'static str) -> Answer {
        let token = self.token().await;
        let mut call = Call::new("GET", EVENTS, &[self.project(), session]).with_token(&token);
        call.query = query;
        self.platformed.send(call).await
    }

    /// Every event of the session, as `{seq, turn, at, event}`.
    pub async fn events(&self, session: &str) -> Vec<Value> {
        let page = self.events_page(session, "?limit=500").await;
        assert_eq!(page.status, 200);
        page.json()["events"].as_array().unwrap().clone()
    }

    /// The type of each event of the session, in order.
    pub async fn kinds(&self, session: &str) -> Vec<String> {
        let events = self.events(session).await;
        events
            .iter()
            .map(|event| event["event"]["type"].as_str().unwrap().to_owned())
            .collect()
    }

    /// The turn `turns` takes up with this replica's ports.
    pub fn turns(&self) -> Loop<'_, super::PgAgents, Platform, EgressModels, Instant> {
        Loop {
            store: &self.platform.agents,
            platform: &self.platform,
            models: &self.platform.models,
            clock: &self.clock,
        }
    }

    pub async fn claim(&self) -> Option<Held> {
        let project = crate::ids::ProjectId::parse(self.project()).unwrap();
        claim_turn(&self.platform.agents, &project).await.unwrap()
    }

    /// Takes up every queued turn as one replica does, until none is left: how each went.
    pub async fn take(&self) -> Vec<Result<Taken, TurnError>> {
        let mut taken = Vec::new();
        while let Some(held) = self.claim().await {
            taken.push(take_up(&self.turns(), &held).await);
        }
        taken
    }

    /// The reason the session's last turn ended with.
    pub async fn ended(&self, session: &str) -> Value {
        let events = self.events(session).await;
        let last = events.last().unwrap()["event"].clone();
        assert_eq!(last["type"], "turn_ended", "{events:?}");
        last
    }

    /// Runs as the superuser.
    pub async fn admin_sql(&self, sql: &str) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(sql.to_owned()))
            .execute(&self.platformed.database.admin)
            .await
            .unwrap();
    }
}

impl Agents {
    /// Records `step`'s model call and its answer, `Recorded.`, as `egress` does.
    pub async fn answered_as_egress(&self, session: &str, step: &str) {
        let internal = self.models.internal.get().unwrap();
        let mut record = json!({
            "project_id": self.project(), "session_id": session, "session_step": step,
            "agent": "assistant", "provider": {"name": "anthropic", "kind": "anthropic"},
            "model": "claude-sonnet-4-5",
            "fingerprint": {"tools": "a".repeat(64), "instructions": "b".repeat(64),
                            "messages": ["c".repeat(64)]}
        });
        record["request"] = json!(model_request(&self.platform.requests, &record));
        let (status, recorded) = send_internal(internal, "/internal/v1/model-calls", &record).await;
        assert_eq!(status, 201, "{recorded}");
        let entry = recorded["entry_id"].as_i64().unwrap();
        let (posted, _) = outcome(&json!(self.project()), says("Recorded."), entry);
        let path = format!("/internal/v1/records/{entry}/outcome");
        assert_eq!(
            send_internal(internal, &path, &posted.unwrap()).await.0,
            201
        );
    }

    /// Posts the held model call's outcome, an answer of `text`, as `egress` does once the model
    /// wrote the rest.
    pub async fn answer_held(&self, text: &str) {
        let entry = self.models.script.lock().unwrap().held.take().unwrap();
        let internal = self.models.internal.get().unwrap();
        let (posted, _) = outcome(&json!(self.project()), says(text), entry);
        let path = format!("/internal/v1/records/{entry}/outcome");
        assert_eq!(
            send_internal(internal, &path, &posted.unwrap()).await.0,
            201
        );
    }

    /// Makes every model call older than `egress` may still take on it, as the superuser, past
    /// the record's guard.
    pub async fn age_record(&self) {
        self.admin_sql(
            "BEGIN; SET LOCAL session_replication_role = replica;
             UPDATE record_entry SET recorded_at = recorded_at - interval '1 hour';
             COMMIT;",
        )
        .await;
    }
}

/// A new random id, made by PostgreSQL.
pub async fn new_id(platformed: &Platformed) -> String {
    sqlx::query_scalar("SELECT gen_random_uuid()::text")
        .fetch_one(&platformed.database.admin)
        .await
        .unwrap()
}
