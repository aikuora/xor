//! Attacks on model calls, each through egress's served API, real rig and the test model provider
//! on 127.0.0.1: sending one provider's call with another's key, keeping a key after its provider
//! changed kind, making the key come back in the answer, mixing model keys with connector
//! credentials, an answer that never ends, and a model id that rewrites the provider's path.

use std::time::Duration;

use link::StreamLimits;
use model::Received;
use schema::Served;
use serde_json::{Value, json};

use super::model_calls::{
    CALL_MODEL, KEY, SECOND_KEY, answered, call, egress, model_ports, platform, script, served,
};
use super::{SEND_CALL, notes_call, ports};
use crate::call_api;
use crate::calls::credential_forms;
use crate::models::ANSWER_LIMITS;
use crate::testing::claims;

/// The value of `name` in what the provider received.
fn header<'a>(received: &'a Received, name: &str) -> Option<&'a str> {
    (received.headers.iter())
        .find(|(header, _)| header == name)
        .map(|(_, value)| value.as_str())
}

/// Whether anything of `received`, head or body, holds `key`.
fn carries(received: &Received, key: &str) -> bool {
    received.body.contains(key)
        || received
            .headers
            .iter()
            .any(|(_, value)| value.contains(key))
}

#[tokio::test]
async fn two_providers_of_one_kind_each_send_their_calls_with_their_own_key() {
    let (served, running, _) = served(ANSWER_LIMITS).await;
    for provider in ["main", "second", "main"] {
        let (status, lines) = answered(&served, &call(provider, "anthropic", "claude", "hi")).await;
        assert_eq!(
            (status, lines.last()),
            (200, Some(&json!({"end": {"entry_id": 42}})))
        );
    }
    let received = running.models.received("claude");
    let keys: Vec<Option<&str>> = received
        .iter()
        .map(|asked| header(asked, "x-api-key"))
        .collect();
    assert_eq!(keys, [Some(KEY), Some(SECOND_KEY), Some(KEY)]);
    assert!(!carries(&received[0], SECOND_KEY) && !carries(&received[1], KEY));
}

#[tokio::test]
async fn a_provider_whose_kind_changed_under_the_same_name_sends_nothing_with_its_old_key() {
    let (served, running, asked) = served(ANSWER_LIMITS).await;
    answered(&served, &call("main", "anthropic", "claude", "hi")).await;
    // The same name, now of kind `openai`: vault holds no key of that kind for it.
    let (status, lines) = answered(&served, &call("main", "openai", "gpt", "hi")).await;
    assert_eq!(status, 200);
    assert_eq!(lines, [json!({"failed": {"code": "key_refused"}})]);
    assert_eq!(running.models.received("gpt"), []);
    let asked = asked.lock().unwrap();
    assert_eq!(
        claims(&asked.credentials[1]["request"])["provider"],
        json!({"name": "main", "kind": "openai"})
    );
}

/// Pieces that carry every form of `key`, each cut in two, the key also one byte per piece, and a
/// choice whose input holds it.
fn echoing(key: &str) -> Value {
    let mut text = vec!["Your key is ".to_owned()];
    for form in credential_forms(key) {
        let middle = form.len() / 2;
        text.extend([
            form[..middle].to_owned(),
            form[middle..].to_owned(),
            ", ".to_owned(),
        ]);
    }
    text.extend(key.chars().map(String::from));
    json!([{
        "reasoning": [key],
        "text": text,
        "choices": [{"tool": "add_note", "input": {"text": key, "encoded": credential_forms(key)}}]
    }])
}

#[tokio::test]
async fn a_key_the_provider_echoes_in_any_form_even_split_never_reaches_a_line_or_the_record() {
    let (served, running, asked) = served(ANSWER_LIMITS).await;
    script(&running, "claude", echoing(KEY));
    script(&running, "gpt", echoing(KEY));
    for (provider, kind, model) in [("main", "anthropic", "claude"), ("openai", "openai", "gpt")] {
        let answer = served
            .call(&CALL_MODEL, &[], Some(&call(provider, kind, model, "hi")))
            .await
            .unwrap();
        let body = String::from_utf8(answer.body).unwrap();
        assert!(body.contains("[credential]"), "{body}");
        assert!(body.ends_with("{\"end\":{\"entry_id\":42}}\n"), "{body}");
        for form in credential_forms(KEY) {
            assert!(!body.contains(&form), "{form} in {body}");
        }
    }
    let outcomes = serde_json::to_string(&asked.lock().unwrap().outcomes).unwrap();
    for form in credential_forms(KEY) {
        assert!(!outcomes.contains(&form), "{form} in {outcomes}");
    }
}

#[tokio::test]
async fn a_model_call_asks_vault_only_for_a_model_key_and_a_connector_call_only_for_a_connector_s()
{
    let (served, _running, asked) = served(ANSWER_LIMITS).await;
    answered(&served, &call("main", "anthropic", "claude", "hi")).await;
    let credentials = std::mem::take(&mut asked.lock().unwrap().credentials);
    assert_eq!(credentials.len(), 1);
    assert_eq!(
        credentials[0]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["request"]
    );
    let named = claims(&credentials[0]["request"]);
    assert_eq!(
        (&named["purpose"], &named["project_id"], &named["provider"]),
        (
            &json!("model"),
            &json!(super::outbound::PROJECT),
            &json!({"name": "main", "kind": "anthropic"})
        )
    );
    let (base, asked) = platform(false).await;
    let connectors = Served::start(call_api(ports(&base, &base))).await.unwrap();
    connectors
        .call(&SEND_CALL, &[], Some(&notes_call()))
        .await
        .unwrap();
    let credentials = &asked.lock().unwrap().credentials;
    assert_eq!(credentials.len(), 1);
    let named = claims(&credentials[0]["request"]);
    assert_eq!(named["purpose"], "connector");
    assert!(named.get("provider").is_none());
}

/// egress over a platform and the test model provider at the `anthropic` address, each answer
/// within `limits`.
async fn limited(limits: StreamLimits) -> (Served, model::Running) {
    let (base, _) = platform(false).await;
    let running = model::start().await.unwrap();
    let anthropic = [("anthropic", running.provider.as_str())];
    (
        egress(model_ports(&base, &anthropic, limits)).await,
        running,
    )
}

fn limits(bytes: usize, total_ms: u64, silence_ms: u64) -> StreamLimits {
    StreamLimits {
        bytes,
        total: Duration::from_millis(total_ms),
        silence: Duration::from_millis(silence_ms),
    }
}

/// The last line of the answer `answer` gets, scripted for the model `m`.
async fn ends(served: &Served, running: &model::Running, answer: Value) -> Value {
    script(running, "m", json!([answer]));
    let (status, lines) = answered(served, &call("main", "anthropic", "m", "hi")).await;
    assert_eq!(status, 200);
    lines.last().cloned().unwrap()
}

#[tokio::test]
async fn an_answer_is_cut_at_its_size_its_total_time_and_its_silence() {
    let (served, running) = limited(limits(64 * 1024, 10_000, 5_000)).await;
    let large = json!({"text": vec!["a".repeat(8 * 1024); 16]});
    assert_eq!(
        ends(&served, &running, large).await,
        json!({"failed": {"code": "answer_too_large"}})
    );
    let (served, running) = limited(limits(1024 * 1024, 500, 10_000)).await;
    let endless = json!({"text": ["a", "b"], "hold_after": 1});
    assert_eq!(
        ends(&served, &running, endless).await,
        json!({"failed": {"code": "answer_too_slow"}})
    );
    let (served, running) = limited(limits(1024 * 1024, 10_000, 300)).await;
    for silent in [
        json!({"text": ["a"], "hold": true}),
        json!({"text": ["a", "b"], "hold_after": 1}),
    ] {
        assert_eq!(
            ends(&served, &running, silent).await,
            json!({"failed": {"code": "provider_unavailable"}})
        );
    }
}

#[tokio::test]
async fn a_model_id_carrying_a_path_is_refused_with_nothing_sent() {
    let (served, running, asked) = served(ANSWER_LIMITS).await;
    for model in [
        "../v1/complete",
        "claude/../../admin",
        "claude?beta=1",
        "claude#x",
        "%2e%2e",
    ] {
        let (status, _) = answered(&served, &call("main", "anthropic", model, "hi")).await;
        assert_eq!(status, 400, "{model}");
        assert_eq!(running.models.received(model), []);
    }
    assert_eq!(asked.lock().unwrap().records, [] as [Value; 0]);
}
