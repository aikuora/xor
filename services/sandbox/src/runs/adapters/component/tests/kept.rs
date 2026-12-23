//! Kept compiled components, through a project's runtime, each test a runtime of a process started
//! after idling, whose run names the version whose component is the project's file, which
//! `conductor` answers. What one runtime keeps, a new one of the same project and key loads without
//! compiling; any other file is removed and the component compiled again. A kept file is told
//! apart from a fresh compile by what it runs: a test keeps, under the name of a component that
//! answers, one that traps, as this sandbox would have kept it, so a run that traps loaded the
//! kept file and a run that answers compiled the project's own.

use hmac::Mac as _;
use sha2::{Digest as _, Sha256};

use super::*;
use crate::digest::sha256;

const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const OTHER: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
/// A `run` that traps.
const TRAPS: &str = "unreachable";

fn main_key(byte: u8) -> Key {
    Key::read(&[byte; KEY_BYTES][..]).unwrap()
}

/// One test's project: the file of its component, and the folder its compiled one is kept in.
struct Project {
    component: PathBuf,
    kept: PathBuf,
}

/// A project of `test` whose component's core `run` function has `body`, with nothing kept yet.
fn project(test: &str, body: &str) -> Project {
    let root = std::env::temp_dir().join(format!("xor-kept-{test}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let component = root.join("project.wat");
    std::fs::write(&component, super::component(body)).unwrap();
    Project {
        component,
        kept: root.join("compiled").join(PROJECT),
    }
}

/// A new runtime of `project`, its compiled component kept under `key`, `conductor` answering the
/// project's file as `VERSION`'s component.
fn runtime(project: &Project, key: &Key) -> ComponentRuntime<Source> {
    let limits = RunLimits {
        time_millis: LIMIT_MILLIS,
        memory_bytes: RUN_MEMORY_MAX_BYTES,
    };
    let kept = Kept::new(project.kept.clone(), key.clone());
    let source = Source {
        components: HashMap::from([(
            VERSION.to_owned(),
            std::fs::read(&project.component).unwrap(),
        )]),
        asked: Mutex::default(),
    };
    ComponentRuntime::new(source, kept, limits).unwrap()
}

/// What a component that answers returns.
const ANSWERED: &str = "{}";
/// Why a run whose component traps stopped.
const TRAPPED: &str = "the tool stopped with an error";

/// What the tool returned in a new runtime of `project` under `key`, or why its run stopped.
async fn ran(project: &Project, key: &Key) -> String {
    let runtime = runtime(project, key);
    let tools = Tools::Kept {
        version: VERSION.to_owned(),
        sha256: sha256(&std::fs::read(&project.component).unwrap()),
    };
    let ran = run_from(
        &runtime,
        ("curate", tools),
        &Route::default(),
        &Gate::default(),
    )
    .await;
    ran.map_or_else(
        |stopped| stopped.0,
        |run| returned(run).unwrap_or_else(|failure| failure),
    )
}

/// The names of the files kept for `project`.
fn kept(project: &Project) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(&project.kept)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The one file kept for `project`, by name.
fn only_kept(project: &Project) -> String {
    let names = kept(project);
    assert_eq!(names.len(), 1, "{names:?}");
    names[0].clone()
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::new(), |hex, byte| hex + &format!("{byte:02x}"))
}

/// A kept file: the tag `key` makes over `name` and `compiled`, then `compiled`.
fn tagged(key: &Key, name: &str, compiled: &[u8]) -> Vec<u8> {
    let tag = key
        .tagger()
        .chain_update(name.as_bytes())
        .chain_update(compiled)
        .finalize()
        .into_bytes();
    [tag.as_slice(), compiled].concat()
}

/// Keeps as `name` a component whose `run` has `body`, compiled by an engine like the runtime's
/// and tagged under `key`, as this sandbox keeps one; the file it wrote.
fn plant(project: &Project, name: &str, key: &Key, body: &str) -> Vec<u8> {
    let engine = runtime(project, key).engine.clone();
    let compiled = Component::new(&engine, super::component(body))
        .unwrap()
        .serialize()
        .unwrap();
    let file = tagged(key, name, &compiled);
    std::fs::create_dir_all(&project.kept).unwrap();
    std::fs::write(project.kept.join(name), &file).unwrap();
    file
}

/// Whether the file kept as `name` carries the tag `key` makes over its name and bytes.
fn tag_checks(project: &Project, name: &str, key: &Key) -> bool {
    let file = std::fs::read(project.kept.join(name)).unwrap();
    let (tag, compiled) = file.split_at(32);
    key.tagger()
        .chain_update(name.as_bytes())
        .chain_update(compiled)
        .verify_slice(tag)
        .is_ok()
}

#[tokio::test]
async fn a_kept_component_is_loaded_by_a_new_runtime_of_its_project_without_compiling() {
    let project = project("loaded", ANSWER);
    let key = main_key(1).of_project(PROJECT);
    assert_eq!(ran(&project, &key).await, ANSWERED);
    let name = only_kept(&project);
    let digest = hex(&Sha256::digest(std::fs::read(&project.component).unwrap()));
    let (component, compatibility) = name.split_once('-').unwrap();
    assert_eq!((component, compatibility.len()), (digest.as_str(), 64));
    assert!(tag_checks(&project, &name, &key));
    assert_eq!(ran(&project, &key).await, ANSWERED);
    plant(&project, &name, &key, TRAPS);
    assert_eq!(ran(&project, &key).await, TRAPPED);
    assert_eq!(kept(&project), [name]);
}

#[tokio::test]
async fn a_kept_file_with_one_byte_changed_in_its_body_or_its_tag_is_removed_and_compiled_again() {
    for (case, from_end) in [("body", true), ("tag", false)] {
        let project = project(&format!("changed-{case}"), ANSWER);
        let key = main_key(1).of_project(PROJECT);
        assert_eq!(ran(&project, &key).await, ANSWERED);
        let name = only_kept(&project);
        let mut changed = plant(&project, &name, &key, TRAPS);
        let at = if from_end { changed.len() - 1 } else { 0 };
        changed[at] ^= 1;
        std::fs::write(project.kept.join(&name), &changed).unwrap();
        assert_eq!(ran(&project, &key).await, ANSWERED, "{case}");
        assert_eq!(kept(&project), [name.as_str()]);
        let now = std::fs::read(project.kept.join(&name)).unwrap();
        assert_ne!(now, changed, "{case}");
        assert!(tag_checks(&project, &name, &key), "{case}");
    }
}

#[tokio::test]
async fn another_projects_kept_file_under_this_projects_name_is_not_loaded() {
    let project = project("foreign", ANSWER);
    let main = main_key(1);
    let key = main.of_project(PROJECT);
    assert_eq!(ran(&project, &key).await, ANSWERED);
    let name = only_kept(&project);
    let foreign = plant(&project, &name, &main.of_project(OTHER), TRAPS);
    assert_eq!(ran(&project, &key).await, ANSWERED);
    assert_ne!(std::fs::read(project.kept.join(&name)).unwrap(), foreign);
    assert!(tag_checks(&project, &name, &key));
}

#[tokio::test]
async fn a_file_kept_before_a_restart_under_another_main_key_is_not_loaded() {
    let project = project("restart", ANSWER);
    let before = main_key(1).of_project(PROJECT);
    let after = main_key(2).of_project(PROJECT);
    assert_eq!(ran(&project, &before).await, ANSWERED);
    let name = only_kept(&project);
    plant(&project, &name, &before, TRAPS);
    assert_eq!(ran(&project, &after).await, ANSWERED);
    assert!(tag_checks(&project, &name, &after));
    assert!(!tag_checks(&project, &name, &before));
}

#[tokio::test]
async fn a_changed_project_component_gets_a_new_name_and_its_own_compile() {
    let project = project("changed-component", ANSWER);
    let key = main_key(1).of_project(PROJECT);
    assert_eq!(ran(&project, &key).await, ANSWERED);
    let first = only_kept(&project);
    std::fs::write(&project.component, super::component(TRAPS)).unwrap();
    assert_eq!(ran(&project, &key).await, TRAPPED);
    let second = only_kept(&project);
    assert_ne!(first, second);
    assert_eq!(
        first.split_once('-').unwrap().1,
        second.split_once('-').unwrap().1
    );
}

#[tokio::test]
async fn a_file_kept_for_the_projects_earlier_component_is_not_loaded_under_its_new_ones_name() {
    let project = project("earlier-component", TRAPS);
    let key = main_key(1).of_project(PROJECT);
    assert_eq!(ran(&project, &key).await, TRAPPED);
    let earlier = only_kept(&project);
    let earlier_file = std::fs::read(project.kept.join(&earlier)).unwrap();
    std::fs::write(&project.component, super::component(ANSWER)).unwrap();
    assert_eq!(ran(&project, &key).await, ANSWERED);
    let name = only_kept(&project);
    assert_ne!(name, earlier);
    std::fs::write(project.kept.join(&name), &earlier_file).unwrap();
    assert_eq!(ran(&project, &key).await, ANSWERED);
    assert_eq!(kept(&project), [name.as_str()]);
    assert_ne!(
        std::fs::read(project.kept.join(&name)).unwrap(),
        earlier_file
    );
    assert!(tag_checks(&project, &name, &key));
}

#[test]
fn everything_kept_before_a_start_is_gone_once_the_folder_is_emptied() {
    let project = project("emptied", ANSWER);
    let folder = project.kept.parent().unwrap().to_owned();
    plant(
        &project,
        "a-kept-file",
        &main_key(1).of_project(PROJECT),
        TRAPS,
    );
    std::fs::create_dir_all(folder.join(OTHER).join("nested")).unwrap();
    std::fs::write(folder.join(OTHER).join("nested").join("file"), b"left").unwrap();
    std::fs::write(folder.join("loose"), b"left").unwrap();
    Kept::empty(&folder).unwrap();
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
}

#[test]
fn a_start_whose_folder_cannot_be_emptied_fails() {
    let project = project("not-emptied", ANSWER);
    let not_a_folder = project.component.clone();
    assert!(Kept::empty(&not_a_folder).is_err());
    assert!(Kept::empty(&project.kept.join("missing")).is_err());
    assert!(not_a_folder.exists());
}
