//! A record entry as an event: `CloudEvents` 1.0 in structured JSON, whose `data` names only ids,
//! kinds, outcomes, declared names, numbers and the usage metered against it, and is closed to any
//! other field, so nothing the entry keeps as content or personal data can enter it.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::record::Logged;

const SPEC_VERSION: &str = "1.0";
const CONTENT_TYPE: &str = "application/json";
/// The kinds named by the call they record, whose event's type says it was recorded.
const CALLS: [&str; 2] = ["external_call", "model_call"];
/// The kind of a change of the review setting, whose outcome is the value it set: `on` or `off`.
const REVIEW_CHANGED: &str = "review.changed";
/// The outcome a change of the review setting keeps when it turned it on.
const REVIEW_ON: &str = "on";

/// One entry of a project's record as an event of the engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = Event, examples(json!({
    "specversion": "1.0",
    "id": "412",
    "source": "https://xor.acme.example/v1/projects/7a1c3e5f-0000-4000-8000-000000000001",
    "type": "xor.external_call.answered",
    "time": "2026-12-23T05:41:36.123456Z",
    "subject": "2f1a0e9b-8c7d-4b2e-8d1c-6a3f4e9b8c7d",
    "datacontenttype": "application/json",
    "seq": "17",
    "position": "1042",
    "data": {
        "run": "2f1a0e9b-8c7d-4b2e-8d1c-6a3f4e9b8c7d",
        "step": "4e9b8c7d-2f1a-4b2e-8d1c-6a3f0e9b8c7d",
        "sequence": 1,
        "person": "4b2e8d1c-6a3f-4e9b-8c7d-2f1a0e9b8c7d",
        "tool": "add_note",
        "connector": "notes",
        "endpoint": "create",
        "method": "POST",
        "outcome": "answered",
        "content": "981",
        "usage": [{"meter": "executions", "kind": "external_call", "quantity": 1}]
    }
})))]
pub struct Event {
    /// Always `1.0`.
    pub specversion: String,
    /// The record entry's id, unique within the engine.
    pub id: String,
    /// The project whose record kept the entry: the platform's address, then
    /// `/v1/projects/<project id>`.
    #[schema(format = "uri")]
    pub source: String,
    /// `xor.` and the entry's kind, a thing and what happened to it; a call recorded before it
    /// leaves is `xor.external_call.recorded` or `xor.model_call.recorded`.
    #[serde(rename = "type")]
    #[schema(pattern = r"^xor\.[a-z_]+\.[a-z_]+$")]
    pub kind: String,
    /// When the entry was recorded.
    #[schema(format = DateTime)]
    pub time: String,
    /// The id of the run, version, approval or revoked Grant or credential the entry is about,
    /// when it is about one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
    /// Always `application/json`.
    pub datacontenttype: String,
    /// The entry's number in its project's record, from 1 with no gap, in decimal digits.
    #[schema(pattern = "^[0-9]+$")]
    pub seq: String,
    /// The event's place in the whole engine, in decimal digits: each event's is greater than
    /// that of every event kept before it.
    #[schema(pattern = "^[0-9]+$")]
    pub position: String,
    pub data: Data,
}

/// What the entry names: only ids, kinds, outcomes, declared names, numbers and its usage. Each
/// field is absent when the entry names nothing of it, and no other field is ever sent.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(as = EventData, examples(json!({
    "session": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
    "session_step": "t1/a1/1",
    "agent": "assistant",
    "provider": {"name": "anthropic", "kind": "anthropic"},
    "model": "claude-sonnet-4-5",
    "outcome": "answered",
    "finish": "stop",
    "content": "982",
    "usage": [
        {"meter": "model_tokens", "kind": "input", "quantity": 40},
        {"meter": "model_tokens", "kind": "output", "quantity": 9}
    ]
})))]
pub struct Data {
    /// The person the entry is about, by the engine's opaque id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub person: Option<String>,
    /// The person whose approval an answer was asked of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub asked_by: Option<String>,
    /// The project admin who approved a version's changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub approved_by: Option<String>,
    /// The id of the entry's content, kept apart from the feed, in decimal digits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(pattern = "^[0-9]+$")]
    pub content: Option<String>,
    /// The operator who acted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub operator: Option<String>,
    /// The run of a tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub run: Option<String>,
    /// The run's step: one call it makes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub step: Option<String>,
    /// The run's call, by its place among the run's calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(minimum = 1)]
    pub sequence: Option<i32>,
    /// The agent session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub session: Option<String>,
    /// The model call's step of the session's turn, as `t<turn>/a<answer>/<attempt>`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_step: Option<String>,
    /// The project's version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub version: Option<String>,
    /// The revocation of a Grant or a credential.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub revocation: Option<String>,
    /// The approval opened for the step's effect.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(format = "uuid")]
    pub approval: Option<String>,
    /// The agent, by its declared name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// The run's tool, by its declared name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// The connector, by its declared name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector: Option<String>,
    /// The connector's endpoint the step calls, by its declared name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint: Option<String>,
    /// The HTTP method of the endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<Provider>,
    /// The model's id, as the version declares it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// How a call or a run ended, by its code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    /// Why something was refused, by its code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<String>,
    /// Why a model's answer ended, as its provider named it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish: Option<String>,
    /// The version of the interface tree an approval was answered with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(minimum = 1)]
    pub tree_version: Option<i32>,
    /// The action node of that tree the approval was answered with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    /// Whether the project's review setting requires a second project admin's approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    /// What the entry metered, one quantity per meter and kind.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub usage: Vec<Usage>,
}

/// A model provider, by its declared name and the API it speaks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = EventProvider, examples(json!({"name": "anthropic", "kind": "anthropic"})))]
pub struct Provider {
    pub name: String,
    pub kind: String,
}

/// A quantity metered against the entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[schema(as = EventUsage, examples(json!({"meter": "executions", "kind": "external_call", "quantity": 1})))]
pub struct Usage {
    pub meter: String,
    pub kind: String,
    #[schema(minimum = 0)]
    pub quantity: i64,
}

/// What other modules keep about a batch of entries: the usage metered against each, as
/// `(entry, meter, kind, quantity)`, and by `(id, name)`, each run's tool, the endpoint each step
/// calls and the approval opened for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    pub usage: Vec<(i64, String, String, i64)>,
    pub tools: Vec<(String, String)>,
    pub endpoints: Vec<(String, String)>,
    pub approvals: Vec<(String, String)>,
}

/// The name `id` has among `named`, when it has one.
fn name_of(named: &[(String, String)], id: Option<&String>) -> Option<String> {
    let id = id?;
    named
        .iter()
        .find(|(each, _)| each == id)
        .map(|(_, name)| name.clone())
}

/// The event's type for an entry of `kind`.
pub fn type_of(kind: &str) -> String {
    if CALLS.contains(&kind) {
        format!("xor.{kind}.recorded")
    } else {
        format!("xor.{kind}")
    }
}

/// The id of what an entry of `kind` is about, among what `data` names.
fn subject_of(kind: &str, data: &Data) -> Option<String> {
    match kind.split('.').next() {
        Some("approval") => data.approval.clone(),
        Some("version" | "changes") => data.version.clone(),
        Some("grant" | "credential") => data.revocation.clone(),
        _ => data.run.clone(),
    }
}

/// `entry` of the project whose address is `source`, as an event, with what `known` keeps about
/// it; its position is given only once it is written.
pub fn event_of(source: &str, entry: Logged, known: &Known) -> Event {
    let (id, seq) = (entry.id, entry.seq);
    let (kind, time) = (entry.kind.clone(), entry.recorded_at.clone());
    let data = data_of(entry, known);
    Event {
        specversion: SPEC_VERSION.to_owned(),
        id: id.to_string(),
        source: source.to_owned(),
        kind: type_of(&kind),
        time,
        subject: subject_of(&kind, &data),
        datacontenttype: CONTENT_TYPE.to_owned(),
        seq: seq.to_string(),
        position: String::new(),
        data,
    }
}

/// What an entry of `kind` keeps as its outcome names: its outcome, why it was refused, or, for a
/// change of the review setting, whether it requires a review.
fn outcome_of(
    kind: &str,
    outcome: Option<String>,
) -> (Option<String>, Option<String>, Option<bool>) {
    if kind == REVIEW_CHANGED {
        (None, None, outcome.map(|value| value == REVIEW_ON))
    } else if kind.ends_with(".refused") {
        (None, outcome, None)
    } else {
        (outcome, None, None)
    }
}

/// What `entry` names, with what `known` keeps about it. A refused entry's outcome is why it was
/// refused, and that of a change of the review setting is whether it requires a review.
fn data_of(entry: Logged, known: &Known) -> Data {
    let (outcome, refusal, required) = outcome_of(&entry.kind, entry.outcome);
    let usage = known
        .usage
        .iter()
        .filter(|(id, ..)| *id == entry.id)
        .map(|(_, meter, kind, quantity)| Usage {
            meter: meter.clone(),
            kind: kind.clone(),
            quantity: *quantity,
        })
        .collect();
    let (ids, names) = (entry.ids, entry.names);
    let (tree_version, node) = entry.tree.unzip();
    Data {
        tool: name_of(&known.tools, ids.run.as_ref()),
        endpoint: name_of(&known.endpoints, ids.step.as_ref()),
        approval: name_of(&known.approvals, ids.step.as_ref()),
        person: ids.person,
        asked_by: ids.asked_by,
        approved_by: ids.approved_by,
        content: entry.content.map(|content| content.to_string()),
        operator: ids.operator,
        run: ids.run,
        step: ids.step,
        sequence: entry.sequence,
        session: ids.session,
        session_step: ids.session_step,
        version: ids.version,
        revocation: ids.revocation,
        agent: names.agent,
        connector: names.connector,
        method: names.method,
        provider: names.provider.map(|(name, kind)| Provider { name, kind }),
        model: names.model,
        outcome,
        refusal,
        finish: entry.finish,
        tree_version,
        node,
        required,
        usage,
    }
}
