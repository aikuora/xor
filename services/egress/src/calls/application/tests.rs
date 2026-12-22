use std::future::{Future, ready};
use std::sync::Mutex;

use protocol::Declaration;

use super::super::domain::{Request, Secret};
use super::*;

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

fn call() -> Call {
    Call {
        request: Request {
            project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
            run_id: "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22".to_owned(),
            step_id: "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b".to_owned(),
            sequence: 1,
            connector: "notes".to_owned(),
            endpoint: "create".to_owned(),
            method: "POST".to_owned(),
            path: "/notes".to_owned(),
            declaration: Some(Declaration {
                body: ["text".to_owned()].into(),
            }),
            facts: FACTS.to_owned(),
        },
        body: r#"{ "text": "hello" }"#.to_owned(),
    }
}

/// The facts the call's request names, which its body holds spaced otherwise.
const FACTS: &str = r#"{"text":"hello"}"#;

/// What sending `call` answers, the external system reachable as `reachable` says and
/// `conductor` recording as `recorder` says.
async fn send_of(
    call: &Call,
    recorder: FakeRecorder<'_>,
    reachable: bool,
) -> Result<Answer, SendError> {
    let journal = recorder.journal;
    let ports = Ports {
        recorder,
        credentials: FakeVault(journal),
        external: FakeSystem(journal, reachable),
    };
    send_call(&ports, call).await
}

/// What sending the call answers, the external system reachable as `reachable` says and
/// `conductor` recording as `recorder` says.
async fn send_with(recorder: FakeRecorder<'_>, reachable: bool) -> Result<Answer, SendError> {
    send_of(&call(), recorder, reachable).await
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
        let mut call = call();
        call.body = body.to_owned();
        let sent = send_of(&call, recorder(&journal, Ok(7)), true).await;
        assert!(matches!(sent, Err(SendError::NotItsFacts(_))), "{body}");
        assert!(journal.steps().is_empty(), "{body}");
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
