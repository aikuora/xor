//! The model call route answers only what the outbound requests contract declares, through rig, to
//! the test model provider served in-process at the address of each kind. A fake on 127.0.0.1
//! plays `conductor`'s record and `vault`'s model keys, and keeps what each was asked.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use link::StreamLimits;
use model::Running;
use schema::{Operation, Served};
use serde_json::{Value, json};
use tokio::net::TcpListener;

use super::local;
use super::outbound::{NOWHERE, PROJECT};
use super::{OUTBOUND_KEY, RECORD_KEY, caller, from_egress};
use crate::models::{
    self, ANSWER_LIMITS, Addresses, CallModel, ConductorRecords, ModelPorts, RigProviders,
    VaultKeys,
};
use crate::oidc::{self, Clock, Oidc, ProviderLinks, SystemClock, VaultSecrets};
use crate::outbound_api;
use crate::testing::{claims, model_request};

pub const CALL_MODEL: Operation = Operation {
    contract: "internal/outbound.openapi.json",
    method: "POST",
    path: "/v1/models/calls",
};

const VAULT_KEY: &str = "egress-key";
/// The key of the provider `main`, of kind `anthropic`.
/// It has a `/` and gives a `+` in base64, so its escaped and encoded forms differ from it.
pub const KEY: &str = "sk-ant-api03-test/key>0123456789";
/// The key of the provider `second`, also of kind `anthropic`.
pub const SECOND_KEY: &str = "sk-ant-api03-other-key-9876543210";

/// What the fake `conductor` and `vault` were asked, in order.
#[derive(Default)]
pub struct Asked {
    pub records: Vec<Value>,
    pub outcomes: Vec<Value>,
    pub credentials: Vec<Value>,
}

#[derive(Clone)]
struct Fake {
    asked: Arc<Mutex<Asked>>,
    refuses: bool,
}

async fn record(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if !from_egress(&headers) {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error": "no key"})));
    }
    fake.asked.lock().unwrap().records.push(body);
    if fake.refuses {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error": "not the current step"})),
        );
    }
    (StatusCode::CREATED, Json(json!({"entry_id": 42})))
}

async fn outcome(
    State(fake): State<Fake>,
    Path(entry): Path<i64>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    fake.asked
        .lock()
        .unwrap()
        .outcomes
        .push(json!({"entry": entry, "outcome": body}));
    (StatusCode::CREATED, Json(json!({"entry_id": entry + 1})))
}

/// `vault` opens a model key only for egress's service key, by the provider's name and kind: `main`
/// and `second` are both of kind `anthropic`, and `main` has no key of kind `openai`.
async fn credential(
    State(fake): State<Fake>,
    headers: HeaderMap,
    Json(asked): Json<Value>,
) -> (StatusCode, Json<Value>) {
    fake.asked.lock().unwrap().credentials.push(asked.clone());
    let bearer = headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    let named = claims(&asked["request"]);
    if bearer != Some(&format!("Bearer {VAULT_KEY}")) || named["purpose"] != "model" {
        return (StatusCode::NOT_FOUND, Json(json!({"error": "none"})));
    }
    let provider = &named["provider"];
    let key = match (provider["name"].as_str(), provider["kind"].as_str()) {
        (Some("main"), Some("anthropic")) | (Some("openai"), Some("openai")) => KEY,
        (Some("second"), Some("anthropic")) => SECOND_KEY,
        _ => return (StatusCode::NOT_FOUND, Json(json!({"error": "none"}))),
    };
    (StatusCode::OK, Json(json!({"secret": key})))
}

/// The fake `conductor` and `vault` at one base URL, refusing every model call's record when
/// `refuses`; it records a connector's call too.
pub async fn platform(refuses: bool) -> (String, Arc<Mutex<Asked>>) {
    let fake = Fake {
        asked: Arc::default(),
        refuses,
    };
    let asked = Arc::clone(&fake.asked);
    let routes = Router::new()
        .route("/internal/v1/model-calls", post(record))
        .route(
            "/internal/v1/records",
            post(|| async {
                let call =
                    json!({"method": "POST", "path": "/notes", "facts": "{\"text\":\"hello\"}"});
                (
                    StatusCode::CREATED,
                    Json(json!({"entry_id": 1, "call": call})),
                )
            }),
        )
        .route("/internal/v1/records/{entry}/outcome", post(outcome))
        .route("/v1/credentials", post(credential))
        .with_state(fake);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, routes).await });
    (base, asked)
}

/// The model calls' ports over `platform`, each kind of `bases` at its address, within `limits`.
pub fn model_ports(platform: &str, bases: &[(&str, &str)], limits: StreamLimits) -> ModelPorts {
    let bases: BTreeMap<String, String> = bases
        .iter()
        .map(|(kind, base)| ((*kind).to_owned(), (*base).to_owned()))
        .collect();
    CallModel::new(models::Ports {
        requests: crate::testing::checkers(),
        records: ConductorRecords::new(local(platform).with_key(RECORD_KEY)),
        keys: VaultKeys::new(local(platform), VAULT_KEY),
        providers: RigProviders::new(&Addresses::replaced(&bases).unwrap(), limits).unwrap(),
    })
}

/// Model calls that reach nothing, for the tests of the other outbound routes.
pub fn unreached() -> ModelPorts {
    CallModel::new(models::Ports {
        requests: crate::testing::checkers(),
        records: ConductorRecords::new(local(NOWHERE).with_key(RECORD_KEY)),
        keys: VaultKeys::new(local(NOWHERE), VAULT_KEY),
        providers: RigProviders::new(&Addresses::official(), ANSWER_LIMITS).unwrap(),
    })
}

/// egress serving the outbound requests with `models`, and no OIDC provider.
pub async fn egress(models: ModelPorts) -> Served {
    let providers = oidc::providers(&BTreeMap::new()).unwrap();
    let ports = oidc::Ports {
        requests: crate::testing::checkers(),
        sites: ProviderLinks::new(&providers).unwrap(),
        secrets: VaultSecrets::new(local(NOWHERE), VAULT_KEY),
        clock: Box::new(SystemClock::new()) as Box<dyn Clock>,
    };
    Served::start(outbound_api(Oidc::new(&providers, ports), models, caller()))
        .await
        .unwrap()
        .with_key(OUTBOUND_KEY)
}

/// A platform, the test model provider at the address of both kinds, and egress over them, each
/// answer within `limits`.
pub async fn served(limits: StreamLimits) -> (Served, Running, Arc<Mutex<Asked>>) {
    let (base, asked) = platform(false).await;
    let running = model::start().await.unwrap();
    let openai = format!("{}/v1", running.provider);
    let bases = [
        ("anthropic", running.provider.as_str()),
        ("openai", openai.as_str()),
    ];
    let served = egress(model_ports(&base, &bases, limits)).await;
    (served, running, asked)
}

/// `asked` with the request `conductor` signed for the model call it names, so a test that
/// changes what it names signs it again as `conductor` would.
pub fn signed(mut asked: Value) -> Value {
    asked["request"] = json!(model_request(&asked));
    asked
}

/// A model call of `provider` of `kind` to `model`, asking `text`, with the request `conductor`
/// signed for it.
pub fn call(provider: &str, kind: &str, model: &str, text: &str) -> Value {
    signed(json!({
        "project_id": PROJECT,
        "session_id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
        "session_step": "t1/a1/1",
        "agent": "assistant",
        "provider": {"name": provider, "kind": kind},
        "model": model,
        "call": {
            "instructions": "You keep the user's notes.",
            "messages": [{"role": "user", "text": text}],
            "tools": [
                {"name": "add_note", "description": "Adds a note.", "input_schema": {
                    "type": "object", "properties": {"text": {"type": "string"}}
                }},
                {"name": "list_notes", "description": "Lists the notes.", "input_schema": {"type": "object"}}
            ],
            "output": 1024
        }
    }))
}

/// The lines of an answer's body.
pub fn lines(body: &[u8]) -> Vec<Value> {
    body.split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_slice(line).unwrap())
        .collect()
}

/// Scripts `answers` for `model`.
pub fn script(running: &Running, model: &str, answers: Value) {
    let mut script = json!({"model": model});
    script["answers"] = answers;
    let script = serde_json::from_value(script).unwrap();
    running.models.script(script);
}

/// The answer to `asked`, once its contract declares it, and its lines.
pub async fn answered(served: &Served, asked: &Value) -> (u16, Vec<Value>) {
    let answer = served.call(&CALL_MODEL, &[], Some(asked)).await.unwrap();
    let lines = if answer.status == 200 {
        lines(&answer.body)
    } else {
        Vec::new()
    };
    (answer.status, lines)
}

#[tokio::test]
async fn a_model_call_is_recorded_sent_and_answered_line_by_line_as_declared() {
    let (served, running, asked) = served(ANSWER_LIMITS).await;
    let (status, lines) = answered(
        &served,
        &call("main", "anthropic", "claude-sonnet-4-5", "add a note hello"),
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        lines,
        [
            json!({"choice": {"id": "call_0", "tool": "add_note", "input": {"text": "hello"}}}),
            json!({"end": {"entry_id": 42}}),
        ]
    );
    let asked = asked.lock().unwrap();
    assert_eq!(asked.records[0]["session_step"], "t1/a1/1");
    assert_eq!(
        asked.records[0]["fingerprint"]["messages"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(asked.outcomes[0]["entry"], 42);
    let answer = &asked.outcomes[0]["outcome"]["model_call"]["answered"];
    assert_eq!(answer["finish"], "tool_calls");
    assert_eq!(answer["choices"][0]["tool"], "add_note");
    let requests = running.models.received("claude-sonnet-4-5");
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].path, "/v1/messages");
}

#[tokio::test]
async fn an_openai_model_call_goes_to_the_responses_api_and_streams_its_text() {
    let (served, running, _) = served(ANSWER_LIMITS).await;
    script(
        &running,
        "gpt-5",
        json!([{"reasoning": ["hidden"], "text": ["Hel", "lo"]}]),
    );
    let (status, lines) = answered(&served, &call("openai", "openai", "gpt-5", "hi")).await;
    assert_eq!(status, 200);
    let texts: String = lines
        .iter()
        .filter_map(|line| line["text"]["text"].as_str())
        .collect();
    assert_eq!(texts, "Hello");
    assert!(!serde_json::to_string(&lines).unwrap().contains("hidden"));
    assert_eq!(running.models.received("gpt-5")[0].path, "/v1/responses");
}

#[tokio::test]
async fn each_refusal_before_sending_is_one_the_contract_declares() {
    let (base, asked) = platform(true).await;
    let running = model::start().await.unwrap();
    let anthropic_only = [("anthropic", running.provider.as_str())];
    let served = egress(model_ports(&base, &anthropic_only, ANSWER_LIMITS)).await;
    let refused = answered(&served, &call("main", "anthropic", "m", "hi")).await;
    assert_eq!(refused.0, 409);
    let unreached = answered(&served, &call("openai", "openai", "m", "hi")).await;
    assert_eq!(unreached.0, 404);
    let mut malformed = call("main", "anthropic", "m", "hi");
    malformed["agent"] = json!("Not A Name");
    assert_eq!(answered(&served, &malformed).await.0, 400);
    let mut huge = call("main", "anthropic", "m", "hi");
    huge["call"]["instructions"] = json!("a".repeat(models_max_bytes()));
    assert_eq!(answered(&served, &huge).await.0, 413);
    assert_eq!(asked.lock().unwrap().records.len(), 1);
    assert_eq!(running.models.received("m"), []);
}

fn models_max_bytes() -> usize {
    protocol::MODEL_CALL_MAX_BYTES + 1
}

#[tokio::test]
async fn usage_passes_through_exactly_as_rig_reports_it_each_count_optional() {
    let (served, running, asked) = served(ANSWER_LIMITS).await;
    let usage = json!({
        "input_tokens": 100, "output_tokens": 9, "cache_read_tokens": 30,
        "cache_write_tokens": 20, "reasoning_tokens": 4
    });
    script(&running, "claude", json!([{"text": ["a"], "usage": usage}]));
    script(
        &running,
        "gpt",
        json!([{"text": ["a"], "usage": {"output_tokens": 7}}]),
    );
    answered(&served, &call("main", "anthropic", "claude", "hi")).await;
    answered(&served, &call("openai", "openai", "gpt", "hi")).await;
    let asked = asked.lock().unwrap();
    let usage_of =
        |index: usize| asked.outcomes[index]["outcome"]["model_call"]["answered"]["usage"].clone();
    // The test provider sends Anthropic's input less the cache, as Anthropic does, and rig adds
    // them back.
    assert_eq!(
        usage_of(0),
        json!({
            "input_tokens": 100, "output_tokens": 9, "cached_input_tokens": 30,
            "cache_creation_input_tokens": 20, "reasoning_tokens": 4
        })
    );
    assert_eq!(usage_of(1), json!({"output_tokens": 7}));
}

#[tokio::test]
async fn a_provider_s_limit_of_use_fails_as_rate_limited_with_its_wait_and_an_output_limit_is_told()
{
    let (served, running, asked) = served(ANSWER_LIMITS).await;
    script(
        &running,
        "limited",
        json!([{"fail": 429, "retry_after": 7}]),
    );
    script(
        &running,
        "cut",
        json!([{"text": ["a"], "max_tokens": true}]),
    );
    let (_, limited) = answered(&served, &call("main", "anthropic", "limited", "hi")).await;
    assert_eq!(
        limited,
        [json!({"failed": {"code": "rate_limited", "retry_after": 7}})]
    );
    let (_, cut) = answered(&served, &call("openai", "openai", "cut", "hi")).await;
    assert_eq!(cut.last(), Some(&json!({"end": {"entry_id": 42}})));
    let asked = asked.lock().unwrap();
    assert_eq!(
        asked.outcomes[1]["outcome"]["model_call"]["answered"]["finish"],
        "output_limit"
    );
}

#[test]
fn the_production_answer_limits_are_16_mib_600_seconds_and_120_seconds_of_silence() {
    assert_eq!(
        ANSWER_LIMITS,
        StreamLimits {
            bytes: 16 * 1024 * 1024,
            total: Duration::from_secs(600),
            silence: Duration::from_secs(120),
        }
    );
}
