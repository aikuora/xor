use std::future::{Future, ready};
use std::sync::Mutex;

use serde_json::{Value, json};

use super::super::domain::{Request, Secret};
use super::*;
use crate::testing::{checkers, signed};

/// What the fakes saw, in order.
#[derive(Default)]
struct Journal(Mutex<Vec<String>>);

impl Journal {
    fn note(&self, step: &str) {
        self.0.lock().unwrap().push(step.to_owned());
    }

    fn steps(&self) -> Vec<String> {
        self.0.lock().unwrap().clone()
    }
}

/// `conductor`'s record, which records a call as `recorded` says and takes its outcome as `taken`
/// says.
struct FakeRecorder<'a> {
    journal: &'a Journal,
    recorded: Result<i64, PortError>,
    taken: Result<(), PortError>,
}
struct FakeVault<'a>(&'a Journal);
/// The external system, which answers, or cannot be reached when it is not `reachable`.
struct FakeSystem<'a>(&'a Journal, bool);

impl Recorder for FakeRecorder<'_> {
    fn record(&self, call: &Call) -> impl Future<Output = Result<i64, PortError>> + Send {
        self.journal.note(&format!("record {}", call.body));
        ready(self.recorded.clone())
    }

    fn outcome(
        &self,
        (_, entry): (&Call, i64),
        outcome: Outcome<'_>,
    ) -> impl Future<Output = Result<(), PortError>> + Send {
        let noted = match outcome {
            Outcome::Answered(answer) => format!("{entry} answered {}", answer.body),
            Outcome::Uncertain => format!("{entry} uncertain"),
        };
        self.journal.note(&noted);
        ready(self.taken.clone())
    }
}

impl CredentialStore for FakeVault<'_> {
    fn credential(&self, _: &Request) -> impl Future<Output = Result<Secret, PortError>> + Send {
        self.0.note("credential");
        ready(Ok(Secret::new("a-key".to_owned()).unwrap()))
    }
}

impl ExternalSystem for FakeSystem<'_> {
    fn send(
        &self,
        call: &Call,
        secret: &Secret,
    ) -> impl Future<Output = Result<Answer, PortError>> + Send {
        self.0.note(&format!("send {}", call.body));
        if !self.1 {
            return ready(Err(PortError::Unavailable("timed out".to_owned())));
        }
        ready(Ok(Answer {
            status: 201,
            body: format!("{} with {}", call.body, secret.reveal()),
        }))
    }
}

/// What the call's request names, written as its claims.
fn named() -> Value {
    json!({
        "project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
        "run_id": "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22",
        "step_id": "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b",
        "sequence": 1,
        "connector": "notes",
        "endpoint": "create",
        "method": "POST",
        "path": "/notes",
        "declaration": {"body": ["text"]},
        "facts": FACTS
    })
}

/// The call: the request `conductor` signed for it, and the tool's body.
fn call() -> (String, String) {
    (
        signed("connector", &named()),
        r#"{ "text": "hello" }"#.to_owned(),
    )
}

/// The facts the call's request names, which its body holds spaced otherwise.
const FACTS: &str = r#"{"text":"hello"}"#;

/// What sending `call` answers, the external system reachable as `reachable` says and
/// `conductor` recording as `recorder` says.
async fn send_of(
    (request, body): (String, String),
    recorder: FakeRecorder<'_>,
    reachable: bool,
) -> Result<Answer, SendError> {
    let journal = recorder.journal;
    let ports = Ports {
        requests: checkers(),
        recorder,
        credentials: FakeVault(journal),
        external: FakeSystem(journal, reachable),
    };
    send_call(&ports, (&request, body), protocol::unix_now()).await
}

/// What sending the call answers, the external system reachable as `reachable` says and
/// `conductor` recording as `recorder` says.
async fn send_with(recorder: FakeRecorder<'_>, reachable: bool) -> Result<Answer, SendError> {
    send_of(call(), recorder, reachable).await
}

fn recorder(journal: &Journal, recorded: Result<i64, PortError>) -> FakeRecorder<'_> {
    FakeRecorder {
        journal,
        recorded,
        taken: Ok(()),
    }
}

/// The body recorded and sent is the request's facts, not the tool's body as it wrote it.
#[tokio::test]
async fn records_then_opens_the_credential_then_sends_the_facts_and_has_the_struck_answer_recorded()
{
    let journal = Journal::default();
    let answer = send_with(recorder(&journal, Ok(7)), true).await.unwrap();
    assert_eq!(
        journal.steps(),
        [
            format!("record {FACTS}"),
            "credential".to_owned(),
            format!("send {FACTS}"),
            format!("7 answered {FACTS} with [credential]")
        ]
    );
    assert_eq!(answer.body, format!("{FACTS} with [credential]"));
}

/// External calls attacks 1, 2 and 5: a body that is not exactly its request's facts is refused
/// before anything else, so nothing is recorded, opened or sent.
#[tokio::test]
async fn a_body_that_is_not_its_requests_facts_is_neither_recorded_nor_opened_nor_sent() {
    for body in [
        r#"{"text":"other"}"#,
        r#"{"text":"hello","text":"other"}"#,
        r#"{"text":"hello","Text":"other"}"#,
        r#"{"text":"hello","Authorization":"Bearer forged"}"#,
        "",
    ] {
        let journal = Journal::default();
        let (request, _) = call();
        let sent = send_of((request, body.to_owned()), recorder(&journal, Ok(7)), true).await;
        assert!(matches!(sent, Err(SendError::NotItsFacts(_))), "{body}");
        assert!(journal.steps().is_empty(), "{body}");
    }
}

/// Signed requests: a request that is not one `conductor` signed for a connector call, with a key
/// egress knows, within its time, is refused before anything else, so nothing is recorded,
/// opened or sent.
#[tokio::test]
async fn a_call_without_a_valid_signed_request_is_neither_recorded_nor_opened_nor_sent() {
    let (request, body) = call();
    let other = protocol::RequestKeys::read(&protocol::testing::key_line().unwrap()).unwrap();
    let claims = |issued: i64| -> protocol::RequestClaims {
        let mut claims = named();
        claims["jti"] = json!("8c2e5f4a-1b3d-4e6f-9a0b-2c3d4e5f6a7b");
        claims["iat"] = json!(issued);
        claims["exp"] = json!(issued + 120);
        claims["purpose"] = json!("connector");
        serde_json::from_value(claims).unwrap()
    };
    let now = protocol::unix_now();
    let (header, rest) = request.split_once('.').unwrap();
    let (_, signature) = rest.split_once('.').unwrap();
    let mut altered = named();
    altered["path"] = json!("/notes/1");
    let altered = signed("connector", &altered);
    let altered = format!(
        "{header}.{}.{signature}",
        altered.split('.').nth(1).unwrap()
    );
    let refused = [
        String::new(),
        "not a request".to_owned(),
        other.sign(&claims(now)).unwrap(),
        altered,
        crate::testing::keys().sign(&claims(now - 151)).unwrap(),
        signed(
            "model",
            &json!({"project_id": "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
                    "session_id": "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f", "session_step": "t1/a1/1",
                    "provider": {"name": "anthropic", "kind": "anthropic"}, "model": "m"}),
        ),
    ];
    for request in refused {
        let journal = Journal::default();
        let sent = send_of(
            (request.clone(), body.clone()),
            recorder(&journal, Ok(7)),
            true,
        )
        .await;
        assert_eq!(sent, Err(SendError::NotSigned), "{request}");
        assert!(journal.steps().is_empty(), "{request}");
    }
}

#[tokio::test]
async fn sends_nothing_when_conductor_refuses_or_cannot_be_asked() {
    for failure in [
        PortError::Refused("409".to_owned()),
        PortError::Unavailable("no answer".to_owned()),
    ] {
        let journal = Journal::default();
        assert_eq!(
            send_with(recorder(&journal, Err(failure)), true).await,
            Err(SendError::NotRecorded)
        );
        assert_eq!(journal.steps(), [format!("record {FACTS}")]);
    }
}

/// A call the external system did not answer in time is recorded as uncertain, so its run never
/// sends it again.
#[tokio::test]
async fn a_call_without_an_answer_is_recorded_uncertain() {
    let journal = Journal::default();
    let sent = send_with(recorder(&journal, Ok(7)), false).await;
    assert_eq!(sent, Err(SendError::Unreachable));
    assert_eq!(
        journal.steps(),
        [
            format!("record {FACTS}"),
            "credential".to_owned(),
            format!("send {FACTS}"),
            "7 uncertain".to_owned()
        ]
    );
}

/// `sandbox` is answered only once `conductor` took the answer as the call's outcome.
#[tokio::test]
async fn an_answer_conductor_did_not_take_is_not_given_to_the_run() {
    let journal = Journal::default();
    let refusing = FakeRecorder {
        taken: Err(PortError::Refused("409".to_owned())),
        ..recorder(&journal, Ok(7))
    };
    assert_eq!(send_with(refusing, true).await, Err(SendError::NotTaken));
}
