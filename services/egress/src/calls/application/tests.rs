use std::future::{Future, ready};
use std::sync::Mutex;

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

struct FakeRecorder<'a>(&'a Journal, Result<(), PortError>);
struct FakeVault<'a>(&'a Journal);
struct FakeSystem<'a>(&'a Journal);

impl Recorder for FakeRecorder<'_> {
    fn record(&self, _: &Call) -> impl Future<Output = Result<(), PortError>> + Send {
        self.0.note("record");
        ready(self.1.clone())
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
        self.0.note("send");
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
            sequence: 1,
            connector: "notes".to_owned(),
            endpoint: "create".to_owned(),
            method: "POST".to_owned(),
            path: "/notes".to_owned(),
        },
        body: "hello".to_owned(),
    }
}

async fn send(journal: &Journal, recorded: Result<(), PortError>) -> Result<Answer, SendError> {
    let ports = Ports {
        recorder: FakeRecorder(journal, recorded),
        credentials: FakeVault(journal),
        external: FakeSystem(journal),
    };
    send_call(&ports, &call()).await
}

#[tokio::test]
async fn records_then_opens_the_credential_then_sends() {
    let journal = Journal::default();
    let answer = send(&journal, Ok(())).await.unwrap();
    assert_eq!(journal.steps(), ["record", "credential", "send"]);
    assert_eq!(answer.body, "hello with [credential]");
}

#[tokio::test]
async fn sends_nothing_when_conductor_refuses_or_cannot_be_asked() {
    for failure in [
        PortError::Refused("409".to_owned()),
        PortError::Unavailable("no answer".to_owned()),
    ] {
        let journal = Journal::default();
        assert_eq!(
            send(&journal, Err(failure)).await,
            Err(SendError::NotRecorded)
        );
        assert_eq!(journal.steps(), ["record"]);
    }
}
