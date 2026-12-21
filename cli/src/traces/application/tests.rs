use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::{Future, ready};
use std::path::PathBuf;

use super::super::domain::{SessionSummary, SessionTrace};
use super::*;
use crate::projects::PortError;
use crate::session::{Address, Credential};

const ID: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const OTHER: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
const SESSION: &str = "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f";

/// The operation API: it answers one session, and records what it was asked.
struct FakeOperation(RefCell<Vec<String>>);

fn summary() -> SessionSummary {
    SessionSummary {
        id: SESSION.to_owned(),
        agent: "assistant".to_owned(),
        state: "idle".to_owned(),
        created_at: "2026-12-21T10:00:00Z".to_owned(),
    }
}

impl Operation for FakeOperation {
    fn sessions(
        &self,
        session: &Session,
        project: &str,
        limit: Option<u8>,
    ) -> impl Future<Output = Result<Sessions, PlatformError>> {
        let operator = session.credential.expose();
        self.0
            .borrow_mut()
            .push(format!("sessions of {project} as {operator}, {limit:?}"));
        ready(Ok(Sessions {
            sessions: vec![summary()],
        }))
    }

    fn trace(
        &self,
        session: &Session,
        project: &str,
        id: &SessionId,
    ) -> impl Future<Output = Result<SessionTrace, PlatformError>> {
        let operator = session.credential.expose();
        let id = id.as_str();
        self.0
            .borrow_mut()
            .push(format!("trace {id} of {project} as {operator}"));
        ready(if id == SESSION {
            Ok(SessionTrace {
                session: summary(),
                turns: Vec::new(),
            })
        } else {
            Err(PlatformError::Refused {
                status: 404,
                message: "no such session".to_owned(),
            })
        })
    }
}

struct Files(BTreeMap<PathBuf, String>);

impl crate::projects::Files for Files {
    fn read(&self, path: &Path) -> Result<Option<String>, PortError> {
        Ok(self.0.get(path).cloned())
    }

    fn write(&self, _path: &Path, _text: &str) -> Result<(), PortError> {
        Ok(())
    }
}

fn ports(with_file: bool) -> Ports<FakeOperation, Files> {
    let file = format!(r#"{{"projects": {{"http://127.0.0.1:8080": "{ID}"}}}}"#);
    let held = if with_file {
        BTreeMap::from([(PathBuf::from("xor/.xor/project.json"), file)])
    } else {
        BTreeMap::new()
    };
    Ports {
        operation: FakeOperation(RefCell::new(Vec::new())),
        files: Files(held),
    }
}

fn session() -> Session {
    Session {
        address: Address::parse("http://127.0.0.1:8080").unwrap(),
        credential: Credential::parse("operator-secret").unwrap(),
    }
}

fn target<'a>(session: &'a Session, project: Option<&'a str>) -> Target<'a> {
    Target {
        folder: Path::new("xor"),
        session,
        project,
    }
}

#[tokio::test]
async fn the_sessions_of_the_folders_project_are_read_as_the_operator() {
    let ports = ports(true);
    let session = session();
    let (project, read) = sessions(&ports, &target(&session, None), Some(5))
        .await
        .unwrap();
    assert_eq!(project, ID);
    assert_eq!(read.sessions, [summary()]);
    let asked = ports.operation.0.borrow().clone();
    assert_eq!(
        asked,
        [format!("sessions of {ID} as operator-secret, Some(5)")]
    );
}

#[tokio::test]
async fn project_picks_another_project_than_the_folders() {
    let ports = ports(false);
    let session = session();
    let (project, _) = sessions(&ports, &target(&session, Some(OTHER)), None)
        .await
        .unwrap();
    assert_eq!(project, OTHER);
    let refused = sessions(&ports, &target(&session, Some("../x")), None)
        .await
        .unwrap_err();
    assert!(matches!(refused, TracesError::Projects(_)), "{refused}");
}

#[tokio::test]
async fn a_folder_without_its_project_asks_for_one() {
    let ports = ports(false);
    let session = session();
    let id = SessionId::parse(SESSION).unwrap();
    let missing = trace(&ports, &target(&session, None), &id)
        .await
        .unwrap_err();
    assert!(
        missing.to_string().contains("pass `--project`"),
        "{missing}"
    );
    assert!(ports.operation.0.borrow().is_empty());
}

#[tokio::test]
async fn a_trace_is_the_platforms_answer_or_its_refusal() {
    let ports = ports(true);
    let session = session();
    let id = SessionId::parse(SESSION).unwrap();
    let traced = trace(&ports, &target(&session, None), &id).await.unwrap();
    assert_eq!(traced.session, summary());
    let other = SessionId::parse(OTHER).unwrap();
    let refused = trace(&ports, &target(&session, None), &other)
        .await
        .unwrap_err();
    assert_eq!(
        refused.to_string(),
        "the platform refused (404): no such session"
    );
}
