use std::cell::RefCell;
use std::collections::BTreeMap;

use super::super::ports::Created;
use std::future::{Future, ready};

use super::*;
use crate::session::Credential;

const ID: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const OTHER: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

/// Files in memory; a path listed in `broken` cannot be written.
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

struct FakeOperation(Result<Created, PlatformError>);

impl Operation for FakeOperation {
    fn create_project(
        &self,
        _session: &Session,
        _project: &NewProject,
    ) -> impl Future<Output = Result<Created, PlatformError>> {
        ready({ self.0.clone() })
    }
}

fn session() -> Session {
    Session {
        address: Address::parse("http://127.0.0.1:8080").unwrap(),
        credential: Credential::parse("operator-secret").unwrap(),
    }
}

fn created() -> FakeOperation {
    FakeOperation(Ok(Created {
        id: ID.to_owned(),
        invitation: format!("/invitations/{OTHER}"),
    }))
}

fn notes() -> NewProject {
    NewProject::parse("notes", &["https://oidc.acme.example".to_owned()]).unwrap()
}

#[tokio::test]
async fn a_created_project_is_remembered_beside_other_platforms() {
    let files = MemoryFiles::default();
    let path = Path::new("xor").join(PROJECT_FILE);
    let elsewhere = format!(r#"{{"projects": {{"https://xor.acme.example": "{OTHER}"}}}}"#);
    files.held.borrow_mut().insert(path.clone(), elsewhere);
    let made = create(&created(), &files, &session(), &notes(), Path::new("xor"))
        .await
        .unwrap();
    assert_eq!(
        made.invitation,
        format!("http://127.0.0.1:8080/invitations/{OTHER}")
    );
    assert_eq!(made.file, path);
    let address = session().address;
    assert_eq!(
        project_id(&files, Path::new("xor"), &address, None),
        Ok(ID.to_owned())
    );
    let acme = Address::parse("https://xor.acme.example").unwrap();
    assert_eq!(
        project_id(&files, Path::new("xor"), &acme, None),
        Ok(OTHER.to_owned())
    );
}

#[tokio::test]
async fn a_file_that_cannot_be_written_still_shows_the_invitation() {
    let files = MemoryFiles {
        broken: true,
        ..MemoryFiles::default()
    };
    let error = create(&created(), &files, &session(), &notes(), Path::new("xor"))
        .await
        .unwrap_err();
    let ProjectsError::NotWritten { id, invitation, .. } = &error else {
        panic!("{error}");
    };
    assert_eq!((id.as_str(), invitation.ends_with(OTHER)), (ID, true));
}

#[tokio::test]
async fn a_refusal_or_a_strange_answer_writes_nothing() {
    let files = MemoryFiles::default();
    let refused = FakeOperation(Err(PlatformError::Refused {
        status: 401,
        message: "no".to_owned(),
    }));
    assert!(
        create(&refused, &files, &session(), &notes(), Path::new("xor"))
            .await
            .is_err()
    );
    let strange = FakeOperation(Ok(Created {
        id: "../../x".to_owned(),
        invitation: "/invitations/x".to_owned(),
    }));
    assert!(
        create(&strange, &files, &session(), &notes(), Path::new("xor"))
            .await
            .is_err()
    );
    assert_eq!(files.held.borrow().len(), 0);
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
