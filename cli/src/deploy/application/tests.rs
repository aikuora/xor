use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use std::future::{Future, ready};

use super::*;
use crate::session::{Address, Credential};

const ID: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

/// What the fakes were asked, in order.
type Journal = RefCell<Vec<String>>;

struct FakeBuilder<'a> {
    journal: &'a Journal,
    available: bool,
    install: Result<(), BuildFailure>,
}

impl Builder for FakeBuilder<'_> {
    fn available(&self) -> impl Future<Output = bool> {
        ready({ self.available })
    }

    fn install(&self, folder: &Path) -> impl Future<Output = Result<(), BuildFailure>> {
        ready({
            self.journal
                .borrow_mut()
                .push(format!("install {}", folder.display()));
            self.install.clone()
        })
    }

    fn build(&self, folder: &Path) -> impl Future<Output = Result<(), BuildFailure>> {
        ready({
            self.journal
                .borrow_mut()
                .push(format!("build {}", folder.display()));
            Ok(())
        })
    }
}

struct FakePlatform<'a> {
    journal: &'a Journal,
    /// The states the version reads as, one per read, the last one repeated.
    states: RefCell<Vec<State>>,
}

impl Platform for FakePlatform<'_> {
    fn deploy_credential(
        &self,
        session: &Session,
        project: &str,
    ) -> impl Future<Output = Result<Credential, PlatformError>> {
        ready({
            let operator = session.credential.expose();
            self.journal
                .borrow_mut()
                .push(format!("credential {project} as {operator}"));
            Ok(Credential::parse("deploy-secret").unwrap())
        })
    }

    fn upload(
        &self,
        credential: &Credential,
        project: &str,
        bundle: String,
    ) -> impl Future<Output = Result<u32, PlatformError>> {
        ready({
            let deploy = credential.expose();
            self.journal
                .borrow_mut()
                .push(format!("upload {bundle} to {project} as {deploy}"));
            Ok(7)
        })
    }

    fn version(
        &self,
        _credential: &Credential,
        _project: &str,
        number: u32,
    ) -> impl Future<Output = Result<Version, PlatformError>> {
        ready({
            let mut states = self.states.borrow_mut();
            let state = if states.len() > 1 {
                states.remove(0)
            } else {
                states[0]
            };
            self.journal.borrow_mut().push(format!("read {number}"));
            Ok(Version {
                number,
                state,
                refusal: None,
                changes: Vec::new(),
                project_admins: 1,
                model_providers: Vec::new(),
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

struct Counted<'a>(&'a Journal);

impl Pause for Counted<'_> {
    fn pause(&self) -> impl Future<Output = ()> {
        self.0.borrow_mut().push("pause".to_owned());
        ready(())
    }
}

fn project_files(bundle: Option<&str>) -> Files {
    let mut held = BTreeMap::from([
        (PathBuf::from("xor/package.json"), "{}".to_owned()),
        (
            PathBuf::from("xor/.xor/project.json"),
            format!(r#"{{"projects": {{"http://127.0.0.1:8080": "{ID}"}}}}"#),
        ),
    ]);
    if let Some(bundle) = bundle {
        held.insert(
            PathBuf::from("xor/.xor/build/project.js"),
            bundle.to_owned(),
        );
    }
    Files(held)
}

fn ports(
    journal: &Journal,
    files: Files,
    states: Vec<State>,
) -> Ports<FakeBuilder<'_>, FakePlatform<'_>, Files, Counted<'_>> {
    Ports {
        builder: FakeBuilder {
            journal,
            available: true,
            install: Ok(()),
        },
        platform: FakePlatform {
            journal,
            states: RefCell::new(states),
        },
        files,
        pause: Counted(journal),
    }
}

fn session() -> Session {
    Session {
        address: Address::parse("http://127.0.0.1:8080").unwrap(),
        credential: Credential::parse("operator-secret").unwrap(),
    }
}

async fn run(
    ports: &Ports<FakeBuilder<'_>, FakePlatform<'_>, Files, Counted<'_>>,
    project: Option<&str>,
) -> Result<Version, DeployError> {
    let session = session();
    let target = Target {
        folder: Path::new("xor"),
        session: &session,
        project,
    };
    deploy(ports, &target).await
}

#[tokio::test]
async fn a_deploy_builds_uploads_and_waits_until_the_version_is_built() {
    let journal = Journal::default();
    let ports = ports(
        &journal,
        project_files(Some("bundle")),
        vec![State::Building, State::Building, State::Active],
    );
    let version = run(&ports, None).await.unwrap();
    assert_eq!((version.number, version.state), (7, State::Active));
    assert_eq!(
        *journal.borrow(),
        [
            "install xor",
            "build xor",
            &format!("credential {ID} as operator-secret"),
            &format!("upload bundle to {ID} as deploy-secret"),
            "read 7",
            "pause",
            "read 7",
            "pause",
            "read 7",
        ]
    );
}

#[tokio::test]
async fn a_refused_version_is_the_answer_too() {
    let journal = Journal::default();
    let ports = ports(
        &journal,
        project_files(Some("bundle")),
        vec![State::Refused],
    );
    assert_eq!(run(&ports, None).await.unwrap().state, State::Refused);
}

#[tokio::test]
async fn nothing_is_built_without_a_project_or_pnpm() {
    let journal = Journal::default();
    let mut lost = project_files(Some("bundle"));
    lost.0.remove(Path::new("xor/.xor/project.json"));
    let ports_without_file = ports(&journal, lost, vec![State::Active]);
    let missing = run(&ports_without_file, None).await.unwrap_err();
    assert!(
        matches!(
            missing,
            DeployError::Projects(ProjectsError::NoProject { .. })
        ),
        "{missing}"
    );
    let mut no_pnpm = ports(&journal, project_files(Some("bundle")), vec![State::Active]);
    no_pnpm.builder.available = false;
    assert_eq!(run(&no_pnpm, None).await, Err(DeployError::NoPnpm));
    let mut no_package = project_files(Some("bundle"));
    no_package.0.remove(Path::new("xor/package.json"));
    let not_a_project = run(&ports(&journal, no_package, vec![State::Active]), None).await;
    assert!(matches!(not_a_project, Err(DeployError::NotAProject(_))));
    assert_eq!(*journal.borrow(), Vec::<String>::new());
}

#[tokio::test]
async fn a_failed_install_stops_with_one_line_of_context() {
    let journal = Journal::default();
    let mut ports = ports(&journal, project_files(Some("bundle")), vec![State::Active]);
    ports.builder.install = Err(BuildFailure("exit status: 1".to_owned()));
    let error = run(&ports, None).await.unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with("pnpm install failed (exit status: 1): pnpm refuses a Node")
    );
    assert_eq!(*journal.borrow(), ["install xor"]);
}

#[tokio::test]
async fn a_missing_or_oversized_bundle_is_not_uploaded() {
    let journal = Journal::default();
    let missing = run(
        &ports(&journal, project_files(None), vec![State::Active]),
        None,
    )
    .await;
    assert!(matches!(missing, Err(DeployError::NoBundle(_))));
    let huge = "x".repeat(BUNDLE_MAX_BYTES + 1);
    let oversized = run(
        &ports(&journal, project_files(Some(&huge)), vec![State::Active]),
        None,
    )
    .await;
    assert_eq!(oversized, Err(DeployError::TooLarge(BUNDLE_MAX_BYTES + 1)));
    assert!(
        !journal
            .borrow()
            .iter()
            .any(|each| each.starts_with("upload"))
    );
}

#[tokio::test]
async fn a_chosen_project_is_deployed_and_a_version_that_never_builds_is_given_up() {
    let journal = Journal::default();
    let other = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
    let ports = ports(&journal, project_files(Some("b")), vec![State::Building]);
    assert_eq!(
        run(&ports, Some(other)).await,
        Err(DeployError::StillBuilding(7))
    );
    assert!(
        journal
            .borrow()
            .contains(&format!("upload b to {other} as deploy-secret"))
    );
    let reads = journal
        .borrow()
        .iter()
        .filter(|each| each.starts_with("read"))
        .count();
    assert_eq!(reads, usize::try_from(POLLS).unwrap());
}
