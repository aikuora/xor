use std::future::{Future, ready};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use protocol::{Choice, FailureCode, Finish, ModelCallOutcome, Usage};
use serde_json::{Value, json};
use tokio::sync::Notify;

use super::*;
use crate::models::domain::{Ended, Key, ProviderKind};
use crate::models::ports::{Asking, Listener};
use crate::testing::{checkers, claims, model_request};

const KEY: &str = "sk-ant-test-0123456789";

/// What happened, in order, across the fakes.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<String>>>);

impl Log {
    fn push(&self, event: impl Into<String>) {
        self.0.lock().unwrap().push(event.into());
    }

    fn events(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

struct FakeRecords {
    log: Log,
    refuses: bool,
    outcomes: Arc<Mutex<Vec<Outcome>>>,
    posted: Arc<Notify>,
    /// How many of the next outcomes find `conductor` away, as while it restarts.
    away: Arc<Mutex<usize>>,
    /// Whether `conductor` refuses the next outcome, as one it has already.
    has_it: Arc<Mutex<bool>>,
}

impl Records for FakeRecords {
    fn record(&self, _call: &ModelCallRecord) -> impl Future<Output = Result<i64, PortError>> {
        self.log.push("record");
        ready(if self.refuses {
            Err(PortError::Refused("409".to_owned()))
        } else {
            Ok(42)
        })
    }

    fn outcome(
        &self,
        entry: i64,
        outcome: &Outcome,
    ) -> impl Future<Output = Result<(), PortError>> {
        self.log.push(format!("outcome {entry}"));
        if std::mem::take(&mut *self.has_it.lock().unwrap()) {
            return ready(Err(PortError::Refused("409".to_owned())));
        }
        let mut away = self.away.lock().unwrap();
        if *away > 0 {
            *away -= 1;
            return ready(Err(PortError::Unavailable("connection refused".to_owned())));
        }
        self.outcomes.lock().unwrap().push(outcome.clone());
        self.posted.notify_one();
        ready(Ok(()))
    }
}

struct FakeKeys {
    log: Log,
    opens: bool,
}

impl Keys for FakeKeys {
    fn key(&self, request: &str) -> impl Future<Output = Result<Key, PortError>> {
        let provider = &claims(&json!(request))["provider"]["name"];
        self.log.push(format!("key {}", provider.as_str().unwrap()));
        ready(if self.opens {
            Ok(Key::new(KEY.to_owned()).unwrap())
        } else {
            Err(PortError::Refused("404".to_owned()))
        })
    }
}

/// A provider that says `said`, then ends as `ended`, after waiting `delay`.
struct FakeProviders {
    log: Log,
    said: Vec<Said>,
    ended: Result<Ended, ModelFailure>,
    delay: Duration,
}

impl Providers for FakeProviders {
    fn reaches(&self, kind: ProviderKind) -> bool {
        kind == ProviderKind::Anthropic
    }

    async fn complete<'a>(
        &'a self,
        asking: Asking<'a>,
        listener: &'a dyn Listener,
    ) -> Result<Ended, ModelFailure> {
        self.log.push(format!("send with {}", asking.key.reveal()));
        tokio::time::sleep(self.delay).await;
        for said in &self.said {
            listener.said(said.clone());
        }
        self.ended.clone()
    }
}

fn ended() -> Ended {
    Ended {
        replay: Value::Null,
        finish: Finish::Stop,
        usage: Usage::default(),
    }
}

struct Setup {
    log: Log,
    outcomes: Arc<Mutex<Vec<Outcome>>>,
    posted: Arc<Notify>,
    away: Arc<Mutex<usize>>,
    has_it: Arc<Mutex<bool>>,
    call: CallModel<FakeRecords, FakeKeys, FakeProviders>,
}

fn setup(refuses: bool, opens: bool, provider: (Vec<Said>, Result<Ended, ModelFailure>)) -> Setup {
    let log = Log::default();
    let outcomes = Arc::new(Mutex::new(Vec::new()));
    let posted = Arc::new(Notify::new());
    let away = Arc::new(Mutex::new(0));
    let has_it = Arc::new(Mutex::new(false));
    let call = CallModel::new(Ports {
        requests: checkers(),
        records: FakeRecords {
            log: log.clone(),
            refuses,
            outcomes: Arc::clone(&outcomes),
            posted: Arc::clone(&posted),
            away: Arc::clone(&away),
            has_it: Arc::clone(&has_it),
        },
        keys: FakeKeys {
            log: log.clone(),
            opens,
        },
        providers: FakeProviders {
            log: log.clone(),
            said: provider.0,
            ended: provider.1,
            delay: Duration::ZERO,
        },
    });
    Setup {
        log,
        outcomes,
        posted,
        away,
        has_it,
        call,
    }
}

fn asked(kind: &str) -> ModelCallRequest {
    let mut asked = json!({
        "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
        "session_id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f",
        "session_step": "t1/a1/1",
        "agent": "assistant",
        "provider": {"name": "main", "kind": kind},
        "model": "claude-sonnet-4-5",
        "call": {
            "instructions": "Be brief.",
            "messages": [{"role": "user", "text": "add a note hello"}],
            "tools": [],
            "output": 1024
        }
    });
    asked["request"] = json!(model_request(&asked));
    serde_json::from_value(asked).unwrap()
}

async fn all(mut answering: Answering) -> Vec<ModelLine> {
    let mut lines = Vec::new();
    while let Some(line) = answering.next().await {
        lines.push(line);
    }
    lines
}

#[tokio::test]
async fn a_call_is_recorded_before_it_leaves_and_its_outcome_before_its_end_line() {
    let said = vec![
        Said::Text("I add it.".to_owned()),
        Said::Choice(Choice {
            id: "c1".to_owned(),
            tool: "add_note".to_owned(),
            input: json!({"text": "hello"}),
        }),
    ];
    let setup = setup(false, true, (said, Ok(ended())));
    let lines = all(setup
        .call
        .run(asked("anthropic"), protocol::unix_now())
        .await
        .unwrap())
    .await;
    assert_eq!(
        lines.last(),
        Some(&ModelLine::End(Recorded { entry_id: 42 }))
    );
    assert_eq!(lines.len(), 3);
    assert_eq!(
        setup.log.events(),
        [
            "record",
            "key main",
            &format!("send with {KEY}"),
            "outcome 42"
        ]
    );
    let outcomes = setup.outcomes.lock().unwrap();
    let Some(ModelCallOutcome::Answered(answer)) = &outcomes[0].model_call else {
        panic!("{outcomes:?}");
    };
    assert_eq!(
        (answer.text.as_str(), answer.choices.len()),
        ("I add it.", 1)
    );
}

#[tokio::test]
async fn an_outcome_conductor_is_away_for_is_posted_again_until_it_is_recorded() {
    let said = vec![Said::Text("Hello.".to_owned())];
    let setup = setup(false, true, (said, Ok(ended())));
    *setup.away.lock().unwrap() = 3;
    let lines = all(setup
        .call
        .run(asked("anthropic"), protocol::unix_now())
        .await
        .unwrap())
    .await;
    assert_eq!(
        lines.last(),
        Some(&ModelLine::End(Recorded { entry_id: 42 }))
    );
    let posts = setup.log.events();
    assert_eq!(
        posts.iter().filter(|event| *event == "outcome 42").count(),
        4
    );
    assert_eq!(setup.outcomes.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn an_outcome_conductor_stays_away_for_is_given_up_at_the_calls_limit_and_the_end_line_told()
{
    let said = vec![Said::Text("Hello.".to_owned())];
    let mut setup = setup(false, true, (said, Ok(ended())));
    setup.call = setup.call.with_answer_time(Duration::from_millis(500));
    *setup.away.lock().unwrap() = usize::MAX;
    let lines = tokio::time::timeout(
        Duration::from_secs(5),
        all(setup
            .call
            .run(asked("anthropic"), protocol::unix_now())
            .await
            .unwrap()),
    )
    .await
    .expect("the call ended within its limit");
    assert_eq!(
        lines.last(),
        Some(&ModelLine::End(Recorded { entry_id: 42 }))
    );
    let posts = setup.log.events();
    assert!(posts.iter().filter(|event| *event == "outcome 42").count() >= 2);
    assert!(setup.outcomes.lock().unwrap().is_empty());
}

#[tokio::test]
async fn an_outcome_conductor_refuses_is_not_posted_again_and_the_end_line_is_told() {
    let said = vec![Said::Text("Hello.".to_owned())];
    let setup = setup(false, true, (said, Ok(ended())));
    *setup.has_it.lock().unwrap() = true;
    let lines = all(setup
        .call
        .run(asked("anthropic"), protocol::unix_now())
        .await
        .unwrap())
    .await;
    assert_eq!(
        lines.last(),
        Some(&ModelLine::End(Recorded { entry_id: 42 }))
    );
    let posts = setup.log.events();
    assert_eq!(
        posts.iter().filter(|event| *event == "outcome 42").count(),
        1
    );
}

/// Signed requests: a model call whose request is not one `conductor` signed, within its time, or
/// names another project, session step, provider or model than its body, is refused before
/// anything is recorded, opened or sent; a body naming another provider cannot open its key.
#[tokio::test]
async fn a_model_call_its_signed_request_does_not_name_records_opens_and_sends_nothing() {
    let others: [(&str, Value); 6] = [
        ("project_id", json!("6b1d2f0c-9a01-4c4e-9d55-0b0e7f4e7c55")),
        ("session_id", json!("6b1d2f0c-9a01-4c4e-9d55-0b0e7f4e7c55")),
        ("session_step", json!("t1/a1/2")),
        ("provider", json!({"name": "other", "kind": "anthropic"})),
        ("provider", json!({"name": "main", "kind": "openai"})),
        ("model", json!("claude-opus-4-1")),
    ];
    let mut refused: Vec<ModelCallRequest> = others
        .into_iter()
        .map(|(field, value)| {
            let mut other = serde_json::to_value(asked("anthropic")).unwrap();
            other[field] = value;
            serde_json::from_value(other).unwrap()
        })
        .collect();
    let mut unsigned = asked("anthropic");
    unsigned.request = protocol::SIGNED_REQUEST_EXAMPLE.to_owned();
    refused.push(unsigned);
    let expired = asked("anthropic");
    for asked in refused {
        let setup = setup(false, true, (Vec::new(), Ok(ended())));
        let outcome = setup.call.run(asked, protocol::unix_now()).await;
        assert!(matches!(outcome, Err(CallError::NotSigned)));
        assert_eq!(setup.log.events(), [] as [String; 0]);
    }
    let setup = setup(false, true, (Vec::new(), Ok(ended())));
    let late = protocol::unix_now() + 151;
    let outcome = setup.call.run(expired, late).await;
    assert!(matches!(outcome, Err(CallError::NotSigned)));
    assert_eq!(setup.log.events(), [] as [String; 0]);
}

#[tokio::test]
async fn a_call_conductor_does_not_record_or_of_a_kind_with_no_address_sends_nothing() {
    let refused = setup(true, true, (Vec::new(), Ok(ended())));
    let outcome = refused
        .call
        .run(asked("anthropic"), protocol::unix_now())
        .await;
    assert!(matches!(outcome, Err(CallError::Refused(_))));
    assert_eq!(refused.log.events(), ["record"]);
    let unreached = setup(false, true, (Vec::new(), Ok(ended())));
    let outcome = unreached
        .call
        .run(asked("openai"), protocol::unix_now())
        .await;
    assert!(matches!(outcome, Err(CallError::NoAddress)));
    assert_eq!(unreached.log.events(), [] as [String; 0]);
}

#[tokio::test]
async fn a_key_vault_does_not_open_ends_the_call_as_key_refused_with_nothing_sent() {
    let setup = setup(false, false, (Vec::new(), Ok(ended())));
    let lines = all(setup
        .call
        .run(asked("anthropic"), protocol::unix_now())
        .await
        .unwrap())
    .await;
    assert_eq!(lines, [ModelLine::Failed(failure(FailureCode::KeyRefused))]);
    assert_eq!(setup.log.events(), ["record", "key main", "outcome 42"]);
}

#[tokio::test]
async fn an_answer_past_its_time_ends_as_answer_too_slow() {
    let mut setup = setup(false, true, (Vec::new(), Ok(ended())));
    let ports = Arc::get_mut(&mut setup.call.ports).unwrap();
    ports.providers.delay = Duration::from_secs(5);
    let call = setup.call.with_answer_time(Duration::from_millis(50));
    let lines = all(call
        .run(asked("anthropic"), protocol::unix_now())
        .await
        .unwrap())
    .await;
    assert_eq!(
        lines,
        [ModelLine::Failed(failure(FailureCode::AnswerTooSlow))]
    );
}

#[tokio::test]
async fn an_answer_over_what_conductor_records_ends_as_answer_too_large() {
    let long = "a".repeat(OUTCOME_MAX_BYTES);
    let setup = setup(false, true, (vec![Said::Text(long)], Ok(ended())));
    let lines = all(setup
        .call
        .run(asked("anthropic"), protocol::unix_now())
        .await
        .unwrap())
    .await;
    assert_eq!(
        lines.last(),
        Some(&ModelLine::Failed(failure(FailureCode::AnswerTooLarge)))
    );
}

#[tokio::test]
async fn the_answer_goes_on_to_its_outcome_when_nobody_reads_it() {
    let setup = setup(
        false,
        true,
        (vec![Said::Text("hello".to_owned())], Ok(ended())),
    );
    drop(
        setup
            .call
            .run(asked("anthropic"), protocol::unix_now())
            .await
            .unwrap(),
    );
    tokio::time::timeout(Duration::from_secs(5), setup.posted.notified())
        .await
        .unwrap();
    assert_eq!(setup.outcomes.lock().unwrap().len(), 1);
}

#[test]
fn the_production_answer_time_is_600_seconds() {
    assert_eq!(ANSWER_TIME, Duration::from_secs(600));
    let setup = setup(false, true, (Vec::new(), Ok(ended())));
    assert_eq!(setup.call.answer_time, ANSWER_TIME);
}
