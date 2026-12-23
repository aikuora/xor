//! Project processes as the stand-in of `sandbox project <id>` sees them: each in a process of its
//! own, under a user of its own when the tests run as root and under the tests' own user when not,
//! with its kept folder and its home its user's alone, only the settings it reads, and its keys only
//! on its standard input.

use std::os::unix::fs::MetadataExt as _;
use std::path::Path;

use super::*;
use crate::keys::KEY_BYTES;
use crate::supervisor::users;

const FIRST: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const SECOND: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
/// A setting a project process reads, which it is passed.
const PASSED: (&str, &str) = ("XOR_SANDBOX_POLL_MILLIS", "250");

fn main_key() -> Key {
    Key::read(&[3; KEY_BYTES][..]).unwrap()
}

fn root() -> ConductorRoot {
    ConductorRoot::new("sandbox-work-key").unwrap()
}

/// A folder of this test alone, made empty.
fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("xor-processes-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("compiled")).unwrap();
    std::fs::create_dir_all(folder.join("homes")).unwrap();
    folder
}

/// The tests' own uid, or gid with `-g`.
fn own(flag: &str) -> u32 {
    let output = std::process::Command::new("id").arg(flag).output().unwrap();
    String::from_utf8(output.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

fn me() -> u32 {
    own("-u")
}

/// Users of their own when the tests run as root, which alone may give them; the tests' own user
/// and group for every process when not.
fn test_users() -> Box<dyn Iterator<Item = (u32, u32)> + Send + Sync> {
    if me() == 0 {
        Box::new(users())
    } else {
        Box::new(std::iter::repeat((me(), own("-g"))))
    }
}

/// Project processes running `program`, lodged in `folder`.
fn processes(program: PathBuf, folder: &Path) -> Processes {
    let lodging = Lodging {
        compiled: folder.join("compiled"),
        homes: folder.join("homes"),
        settings: vec![(PASSED.0.to_owned(), PASSED.1.to_owned())],
    };
    Processes::new(program, (main_key(), root()), lodging, test_users())
}

/// A shell script running `script`, standing in for `sandbox project <id>`: `$1` is `project`
/// and `$2` the id.
fn stand_in(name: &str, script: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("xor-supervisor-test-{name}.sh"));
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
    path
}

/// Waits for `project`'s process to exit.
async fn exited(processes: &mut Processes, project: &str) {
    let started = processes.children.get_mut(project).unwrap();
    started.child.wait().await.unwrap();
}

/// What a project process wrote into its home as `name`.
fn received(home: &Path, name: &str) -> Vec<u8> {
    std::fs::read(home.join(name)).unwrap()
}

/// The owner and mode of `path`.
fn owner_and_mode(path: &Path) -> (u32, u32) {
    let metadata = std::fs::symlink_metadata(path).unwrap();
    (metadata.uid(), metadata.permissions().mode() & 0o777)
}

#[tokio::test]
async fn each_project_runs_in_a_process_of_its_own() {
    let folder = folder("own");
    let mut processes = processes(stand_in("sleep", "sleep 30"), &folder);
    processes.start(FIRST).await.unwrap();
    processes.start(SECOND).await.unwrap();
    let ids: Vec<Option<u32>> = processes
        .children
        .values()
        .map(|started| started.child.id())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1], "two projects share a process");
    assert_eq!(
        processes.running(),
        BTreeSet::from([FIRST.to_owned(), SECOND.to_owned()])
    );
}

#[tokio::test]
async fn a_process_that_exited_is_forgotten_with_its_home() {
    let folder = folder("exit");
    let mut processes = processes(stand_in("exit", "cat > /dev/null"), &folder);
    processes.start(FIRST).await.unwrap();
    let home = processes.children[FIRST].home.clone();
    assert!(home.is_dir());
    exited(&mut processes, FIRST).await;
    assert_eq!(processes.running(), BTreeSet::new());
    assert!(!home.exists());
}

#[tokio::test]
async fn a_process_runs_as_its_own_user_with_its_kept_folder_and_home_its_own() {
    let folder = folder("user");
    let script = "id -u > \"$HOME/uid\"; id -g > \"$HOME/gid\"; id -G > \"$HOME/groups\"; pwd > \"$HOME/at\"";
    let mut processes = processes(stand_in("user", script), &folder);
    let kept = folder.join("compiled").join(FIRST);
    std::fs::create_dir_all(&kept).unwrap();
    std::fs::set_permissions(&kept, Permissions::from_mode(0o777)).unwrap();
    std::fs::write(kept.join("left"), "a file an earlier process kept").unwrap();
    processes.start(FIRST).await.unwrap();
    processes.start(SECOND).await.unwrap();
    for project in [FIRST, SECOND] {
        exited(&mut processes, project).await;
    }
    let homes: Vec<PathBuf> = [FIRST, SECOND]
        .iter()
        .map(|project| processes.children[*project].home.clone())
        .collect();
    let user = |home: &Path| -> u32 {
        String::from_utf8(received(home, "uid"))
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    };
    let (first, second) = (user(&homes[0]), user(&homes[1]));
    for (project, home, uid) in [(FIRST, &homes[0], first), (SECOND, &homes[1], second)] {
        let text = |name| String::from_utf8(received(home, name)).unwrap();
        if me() == 0 {
            assert_eq!(text("gid").trim(), uid.to_string(), "its group is its own");
            assert_eq!(text("groups").trim(), uid.to_string(), "no other group");
        }
        let at = std::fs::canonicalize(text("at").trim()).unwrap();
        assert_eq!(at, std::fs::canonicalize(home).unwrap());
        assert_eq!(owner_and_mode(home), (uid, 0o700));
        let kept = folder.join("compiled").join(project);
        assert_eq!(owner_and_mode(&kept), (uid, 0o700));
    }
    assert_eq!(
        owner_and_mode(&folder.join("compiled").join(FIRST).join("left")).0,
        me(),
        "nothing in the folder is given away"
    );
    if me() == 0 {
        assert!(first >= 100_000 && second >= 100_000);
        assert_ne!(first, second, "two processes share a user");
    }
}

#[tokio::test]
async fn a_kept_folder_that_is_a_link_starts_no_process() {
    let folder = folder("link");
    let mut processes = processes(stand_in("link", "exit 0"), &folder);
    let elsewhere = folder.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, folder.join("compiled").join(FIRST)).unwrap();
    let before = owner_and_mode(&elsewhere);
    assert!(processes.start(FIRST).await.is_err());
    assert_eq!(owner_and_mode(&elsewhere), before);
    assert_eq!(std::fs::read_dir(folder.join("homes")).unwrap().count(), 0);
}

#[tokio::test]
async fn the_keys_reach_a_project_process_only_on_its_standard_input() {
    let folder = folder("key");
    let script =
        "cat > \"$HOME/input\"; echo \"$*\" > \"$HOME/arguments\"; env > \"$HOME/environment\"";
    let mut processes = processes(stand_in("key", script), &folder);
    processes.start(FIRST).await.unwrap();
    exited(&mut processes, FIRST).await;
    let home = processes.children[FIRST].home.clone();
    let (kept, conductor) = (main_key().of_project(FIRST), root().of_project(FIRST));
    let mut input = kept.bytes().to_vec();
    input.extend_from_slice(conductor.bytes());
    assert_eq!(received(&home, "input"), input);
    assert_eq!(
        received(&home, "arguments"),
        format!("project {FIRST}\n").as_bytes()
    );
    let environment = received(&home, "environment");
    let shown = String::from_utf8_lossy(&environment).into_owned();
    for key in [&kept, &conductor] {
        let hex = crate::digest::hex(key.bytes());
        assert!(
            !environment
                .windows(KEY_BYTES)
                .any(|bytes| bytes == key.bytes())
        );
        assert!(!shown.contains(&hex) && !shown.contains(&key.bearer()));
    }
    assert!(!shown.contains("sandbox-work-key"));
    // The shell adds its own working folder and level; nothing else is the main process's.
    let mut names: Vec<&str> = shown
        .lines()
        .filter_map(|line| line.split_once('=').map(|(name, _)| name))
        .filter(|name| !["PWD", "OLDPWD", "SHLVL", "_"].contains(name))
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["HOME", "TMPDIR", PASSED.0]);
    assert!(shown.contains(&format!("{}={}", PASSED.0, PASSED.1)));
}
