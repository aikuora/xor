use std::cell::RefCell;
use std::collections::BTreeMap;
use std::future::{Future, ready};

use protocol::{Purpose, Sealed, sealed_info};

use super::super::domain::ClientSecret;
use super::super::ports::{Created, Sealing};
use super::*;
use crate::session::Credential;

const ID: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const OTHER: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
const ISSUER: &str = "https://oidc.acme.example";
const OTHER_ISSUER: &str = "https://login.acme.example";
const TICKET: &str = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b";

/// What the fakes were asked, in order.
type Journal = RefCell<Vec<String>>;

/// Files in memory; none can be written when `broken`.
#[derive(Default)]
pub struct MemoryFiles {
    pub held: RefCell<BTreeMap<PathBuf, String>>,
    pub broken: bool,
}

impl Files for MemoryFiles {
    fn read(&self, path: &Path) -> Result<Option<String>, PortError> {
        Ok(self.held.borrow().get(path).cloned())
    }

    fn write(&self, path: &Path, text: &str) -> Result<(), PortError> {
        if self.broken {
            return Err(PortError("the disk is full".to_owned()));
        }
        self.held
            .borrow_mut()
            .insert(path.to_owned(), text.to_owned());
        Ok(())
    }
}

/// The operation API: it makes the project as `created` says, and refuses to store the secret of
/// `refused_issuer`.
struct FakeOperation<'a> {
    journal: &'a Journal,
    created: Result<Created, PlatformError>,
    refused_issuer: Option<&'a str>,
}

impl Operation for FakeOperation<'_> {
    fn create_project(
        &self,
        _session: &Session,
        project: &NewProject,
    ) -> impl Future<Output = Result<Created, PlatformError>> {
        self.journal
            .borrow_mut()
            .push(format!("create {}", project.name));
        ready({ self.created.clone() })
    }

    fn sealing(
        &self,
        session: &Session,
        project: &str,
        issuer: &str,
    ) -> impl Future<Output = Result<Sealing, PlatformError>> {
        let operator = session.credential.expose();
        self.journal
            .borrow_mut()
            .push(format!("sealing {project} {issuer} as {operator}"));
        ready(Ok(Sealing {
            key: "key-id".to_owned(),
            public_key: "public".to_owned(),
            ticket: TICKET.to_owned(),
        }))
    }

    fn store_client_secret(
        &self,
        _session: &Session,
        project: &str,
        issuer: &str,
        sealed: &Sealed,
    ) -> impl Future<Output = Result<(), PlatformError>> {
        self.journal
            .borrow_mut()
            .push(format!("store {project} {issuer} {}", sealed.ciphertext));
        ready(if self.refused_issuer == Some(issuer) {
            Err(PlatformError::Refused {
                status: 502,
                message: "the credential store failed".to_owned(),
            })
        } else {
            Ok(())
        })
    }
}

/// Standard input holding one line per provider, then nothing.
struct Lines(RefCell<Vec<&'static str>>);

impl Secrets for Lines {
    fn client_secret(&self, _issuer: &str) -> Result<String, PortError> {
        let mut lines = self.0.borrow_mut();
        if lines.is_empty() {
            return Err(PortError("standard input ended".to_owned()));
        }
        Ok(lines.remove(0).to_owned())
    }
}

/// A sealer whose ciphertext names the `info` it sealed for and the secret's length, never the
/// secret.
struct FakeSealer;

impl Sealer for FakeSealer {
    fn seal(
        &self,
        sealing: &Sealing,
        info: &[u8],
        secret: &ClientSecret,
    ) -> Result<Sealed, PortError> {
        let info = String::from_utf8_lossy(info).into_owned();
        Ok(Sealed {
            format: 1,
            key: sealing.key.clone(),
            ticket: sealing.ticket.clone(),
            kind: None,
            enc: "enc".to_owned(),
            ciphertext: format!("{}:{info}", secret.expose().len()),
        })
    }
}

fn session() -> Session {
    Session {
        address: Address::parse("http://127.0.0.1:8080").unwrap(),
        credential: Credential::parse("operator-secret").unwrap(),
    }
}

fn created() -> Created {
    Created {
        id: ID.to_owned(),
        invitation: format!("/console/{ID}/invitations/{OTHER}"),
    }
}

fn ports<'a>(
    journal: &'a Journal,
    created: Result<Created, PlatformError>,
    lines: &[&'static str],
    files: MemoryFiles,
) -> Ports<FakeOperation<'a>, MemoryFiles, Lines, FakeSealer> {
    Ports {
        operation: FakeOperation {
            journal,
            created,
            refused_issuer: None,
        },
        files,
        secrets: Lines(RefCell::new(lines.to_vec())),
        sealer: FakeSealer,
    }
}

fn notes(issuers: &[&str]) -> NewProject {
    let providers: Vec<(String, String)> = issuers
        .iter()
        .map(|issuer| ((*issuer).to_owned(), "xor-client".to_owned()))
        .collect();
    NewProject::parse("notes", &providers).unwrap()
}

#[tokio::test]
async fn a_created_project_is_remembered_beside_other_platforms() {
    let journal = Journal::default();
    let files = MemoryFiles::default();
    let path = Path::new("xor").join(PROJECT_FILE);
    let elsewhere = format!(r#"{{"projects": {{"https://xor.acme.example": "{OTHER}"}}}}"#);
    files.held.borrow_mut().insert(path.clone(), elsewhere);
    let ports = ports(&journal, Ok(created()), &["s3cr3t\n"], files);
    let made = create(&ports, &session(), &notes(&[ISSUER]), Path::new("xor"))
        .await
        .unwrap();
    assert_eq!(
        made.invitation,
        format!("http://127.0.0.1:8080/console/{ID}/invitations/{OTHER}")
    );
    assert_eq!(made.file, path);
    let address = session().address;
    assert_eq!(
        project_id(&ports.files, Path::new("xor"), &address, None),
        Ok(ID.to_owned())
    );
    let acme = Address::parse("https://xor.acme.example").unwrap();
    assert_eq!(
        project_id(&ports.files, Path::new("xor"), &acme, None),
        Ok(OTHER.to_owned())
    );
}

#[tokio::test]
async fn each_secret_is_sealed_for_its_provider_and_stored_in_order() {
    let journal = Journal::default();
    let ports = ports(
        &journal,
        Ok(created()),
        &["first\n", "second-one\n"],
        MemoryFiles::default(),
    );
    let project = notes(&[ISSUER, OTHER_ISSUER]);
    create(&ports, &session(), &project, Path::new("xor"))
        .await
        .unwrap();
    let info = |issuer| {
        String::from_utf8(sealed_info(ID, Purpose::OidcClient, issuer, None, TICKET)).unwrap()
    };
    assert_eq!(
        journal.into_inner(),
        [
            "create notes".to_owned(),
            format!("sealing {ID} {ISSUER} as operator-secret"),
            format!("store {ID} {ISSUER} 5:{}", info(ISSUER)),
            format!("sealing {ID} {OTHER_ISSUER} as operator-secret"),
            format!("store {ID} {OTHER_ISSUER} 10:{}", info(OTHER_ISSUER)),
        ]
    );
}

#[tokio::test]
async fn a_missing_or_invalid_secret_creates_nothing() {
    for lines in [&["only-one\n"][..], &["first\n", "\n"][..]] {
        let journal = Journal::default();
        let ports = ports(&journal, Ok(created()), lines, MemoryFiles::default());
        let project = notes(&[ISSUER, OTHER_ISSUER]);
        let error = create(&ports, &session(), &project, Path::new("xor"))
            .await
            .unwrap_err();
        assert!(error.to_string().contains(OTHER_ISSUER), "{error}");
        assert_eq!(journal.borrow().len(), 0, "{lines:?}");
        assert_eq!(ports.files.held.borrow().len(), 0);
    }
}

#[tokio::test]
async fn a_secret_not_stored_is_named_with_the_project_and_its_invitation() {
    let journal = Journal::default();
    let mut ports = ports(
        &journal,
        Ok(created()),
        &["first\n", "second\n"],
        MemoryFiles::default(),
    );
    ports.operation.refused_issuer = Some(OTHER_ISSUER);
    let project = notes(&[ISSUER, OTHER_ISSUER]);
    let error = create(&ports, &session(), &project, Path::new("xor"))
        .await
        .unwrap_err();
    let ProjectsError::NotStored {
        id,
        invitation,
        failures,
    } = &error
    else {
        panic!("{error}");
    };
    assert_eq!((id.as_str(), invitation.ends_with(OTHER)), (ID, true));
    assert_eq!(failures.len(), 1);
    let text = error.to_string();
    assert!(
        text.contains(&format!(
            "the client secret of {OTHER_ISSUER} was not stored"
        )),
        "{text}"
    );
    assert!(!text.contains(&format!("of {ISSUER} was")), "{text}");
    assert!(
        !text.contains("second"),
        "the secret is never shown: {text}"
    );
    let address = session().address;
    assert_eq!(
        project_id(&ports.files, Path::new("xor"), &address, None),
        Ok(ID.to_owned())
    );
}

#[tokio::test]
async fn a_file_that_cannot_be_written_still_shows_the_invitation() {
    let journal = Journal::default();
    let files = MemoryFiles {
        broken: true,
        ..MemoryFiles::default()
    };
    let ports = ports(&journal, Ok(created()), &["s3cr3t\n"], files);
    let error = create(&ports, &session(), &notes(&[ISSUER]), Path::new("xor"))
        .await
        .unwrap_err();
    let ProjectsError::NotWritten { id, invitation, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!((id.as_str(), invitation.ends_with(OTHER)), (ID, true));
}

#[tokio::test]
async fn a_refusal_or_a_strange_answer_writes_nothing() {
    let journal = Journal::default();
    let refused = Err(PlatformError::Refused {
        status: 401,
        message: "no".to_owned(),
    });
    let strange = Ok(Created {
        id: "../../x".to_owned(),
        invitation: format!("/console/{ID}/invitations/x"),
    });
    // An invitation outside the project's console page.
    let elsewhere = Ok(Created {
        id: ID.to_owned(),
        invitation: format!("/console/{OTHER}/invitations/x"),
    });
    for answer in [refused, strange, elsewhere] {
        let ports = ports(&journal, answer, &["s3cr3t\n"], MemoryFiles::default());
        assert!(
            create(&ports, &session(), &notes(&[ISSUER]), Path::new("xor"))
                .await
                .is_err()
        );
        assert_eq!(ports.files.held.borrow().len(), 0);
    }
    assert!(
        !journal
            .borrow()
            .iter()
            .any(|asked| asked.starts_with("sealing"))
    );
}

#[test]
fn a_chosen_project_wins_and_a_missing_one_says_how_to_make_it() {
    let files = MemoryFiles::default();
    let address = session().address;
    let chosen = project_id(
        &files,
        Path::new("xor"),
        &address,
        Some(&OTHER.to_uppercase()),
    );
    assert_eq!(chosen, Ok(OTHER.to_owned()));
    assert!(project_id(&files, Path::new("xor"), &address, Some("x")).is_err());
    let missing = project_id(&files, Path::new("xor"), &address, None).unwrap_err();
    assert_eq!(
        missing.to_string(),
        "xor/.xor/project.json names no project on http://127.0.0.1:8080: run `xor projects create`, or pass `--project`"
    );
}
