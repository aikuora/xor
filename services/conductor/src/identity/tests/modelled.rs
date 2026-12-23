//! A project whose newest version declares model providers and agents, through conductor's own
//! APIs as `conductor serve` serves them: a project admin enters and revokes a provider's key with
//! an admin act, and `egress` has a model call and its outcome recorded. Sessions' turns are a fake
//! the test sets. Every answer is checked against its contract.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::record::testing::FakeTurns;
use crate::requests::testing::model_request;

use super::governed::{ADMIN, notes};
use super::vault::sealed_model;
use super::{Answer, Call, Platformed, platformed_with};

const RECORD: &str = "internal/record.openapi.json";
/// The agent session every model call test answers.
pub const SESSION: &str = "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f";
/// The model step under way in the session's running turn.
pub const STEP: &str = "t1/a1/1";

/// The notes project with an Anthropic provider and an `OpenAI` one, a model on each, and an agent
/// on each model: `assistant` on Claude, `helper` on GPT.
pub fn agents() -> Value {
    let mut manifest = notes("api.notes.example", "Adds a note.");
    manifest["tools"][0]["input"] =
        json!({"type": "object", "properties": {"text": {"type": "string"}}});
    manifest["providers"] = json!([
        {"name": "anthropic", "kind": "anthropic"},
        {"name": "openai", "kind": "openai"}
    ]);
    manifest["models"] = json!([
        {"name": "standard", "provider": "anthropic", "id": "claude-sonnet-4-5"},
        {"name": "fast", "provider": "openai", "id": "gpt-5"}
    ]);
    manifest["agents"] = json!([
        {"name": "assistant", "description": "Keeps notes.",
         "instructions": "Add a note when asked to.", "model": "standard", "tools": ["add_note"]},
        {"name": "helper", "description": "Helps.",
         "instructions": "Answer briefly.", "model": "fast", "tools": []}
    ]);
    manifest
}

/// A model call of `agent` on `provider` of `kind` and `model`, for the session's step `step`.
pub fn call(project: &str, step: &str, agent: &str, provider: (&str, &str, &str)) -> Value {
    let (name, kind, model) = provider;
    json!({
        "project_id": project, "session_id": SESSION, "session_step": step, "agent": agent,
        "provider": {"name": name, "kind": kind}, "model": model,
        "fingerprint": {"tools": "a".repeat(64), "instructions": "b".repeat(64),
                        "messages": ["c".repeat(64)]}
    })
}

/// An answer of the model, with `usage` as its provider reported it.
pub fn answered(project: &str, usage: &Value) -> Value {
    json!({"project_id": project, "model_call": {"answered": {
        "text": "Noted.", "choices": [], "replay": {"blocks": []}, "finish": "stop",
        "usage": usage
    }}})
}

/// A project whose admin approved a version declaring `agents()`'s providers and agents and entered
/// the keys of both providers, with sessions' turns faked: the platform, the admin's governance token
/// and the turns.
pub async fn modelled() -> (Platformed, String, Arc<FakeTurns>) {
    let turns = Arc::new(FakeTurns::default());
    let shared = turns.clone();
    let platform = platformed_with(|mut platform| {
        platform.turns = shared;
        platform
    })
    .await;
    let governing = platform.admin(ADMIN).await;
    platform.deploy(&agents()).await;
    assert_eq!(platform.approve_newest(&governing).await.status, 200);
    for (name, kind) in [("anthropic", "anthropic"), ("openai", "openai")] {
        let entered = platform.enter_model(&governing, name, kind).await;
        assert_eq!(
            entered.status,
            200,
            "{}",
            String::from_utf8_lossy(&entered.body)
        );
    }
    turns.under_way(SESSION, STEP, "assistant");
    (platform, governing, turns)
}

impl Platformed {
    /// Enters a key for the model provider `name` of `kind`, sealed for the key, the ticket and the
    /// kind its act answered.
    pub async fn enter_model(&self, governing: &str, name: &str, kind: &str) -> Answer {
        self.enter_model_sealed(governing, (name, kind), kind).await
    }

    /// Enters a key for the model provider `name` of `kind`, sealed for the kind `sealed_for`.
    pub async fn enter_model_sealed(
        &self,
        governing: &str,
        (name, kind): (&str, &str),
        sealed_for: &str,
    ) -> Answer {
        let body = json!({"kind": "enter_credential", "purpose": "model",
                          "provider": {"name": name, "kind": kind}});
        self.act(governing, &body, |act| {
            let key = act["key"].as_str().unwrap();
            let ticket = act["ticket"].as_str().unwrap();
            json!({"sealed": sealed_model(key, ticket, sealed_for)})
        })
        .await
    }

    /// Revokes the live key of the model provider `name`, as `governing`.
    pub async fn revoke_model(&self, governing: &str, name: &str, kind: &str) -> Answer {
        let body = json!({"kind": "revoke_credential", "purpose": "model",
                          "provider": {"name": name, "kind": kind}});
        self.act(governing, &body, |_| json!({})).await
    }

    /// `egress`'s request to record the model call `body`, with the request conductor signed for
    /// it unless it carries one.
    pub async fn model_call(&self, body: &Value) -> Answer {
        let mut body = body.clone();
        if body.get("request").is_none() {
            body["request"] = json!(model_request(&self.platform.requests, &body));
        }
        let call = Call::new("POST", "/internal/v1/model-calls", &[]).json(&body);
        self.send_to(&self.internal, RECORD, call).await
    }

    /// `egress`'s request to record `body` as the outcome of the model call `entry`.
    pub async fn outcome(&self, entry: i64, body: &Value) -> Answer {
        let entry = entry.to_string();
        let path = "/internal/v1/records/{entry_id}/outcome";
        let call = Call::new("POST", path, &[&entry]).json(body);
        self.send_to(&self.internal, RECORD, call).await
    }

    /// A model call of `assistant` on Claude for the step under way, recorded: its entry.
    pub async fn recorded_model_call(&self) -> i64 {
        let body = call(&self.project, STEP, "assistant", CLAUDE);
        let recorded = self.model_call(&body).await;
        assert_eq!(
            recorded.status,
            201,
            "{}",
            String::from_utf8_lossy(&recorded.body)
        );
        recorded.json()["entry_id"].as_i64().unwrap()
    }

    /// Each usage row, as its entry, kind and quantity.
    pub async fn usage(&self) -> Vec<(i64, String, i64)> {
        sqlx::query_as(
            "SELECT entry_id, kind, quantity FROM usage WHERE meter = 'model_tokens'
             ORDER BY entry_id, kind",
        )
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }

    /// Each model call entry of `kind`, as its session, session step and outcome.
    pub async fn model_entries(
        &self,
        kind: &str,
    ) -> Vec<(Option<String>, Option<String>, Option<String>)> {
        sqlx::query_as(
            "SELECT session_id::text, session_step, outcome FROM record_entry
             WHERE kind = $1 ORDER BY id",
        )
        .bind(kind)
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }
}

/// The `assistant` agent's provider, its kind and its model.
pub const CLAUDE: (&str, &str, &str) = ("anthropic", "anthropic", "claude-sonnet-4-5");
/// The `helper` agent's provider, its kind and its model.
pub const GPT: (&str, &str, &str) = ("openai", "openai", "gpt-5");
