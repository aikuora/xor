//! Project processes: this same binary, run as `sandbox project <id>`, with the supervisor's own
//! settings, and its project's keys written to its standard input, which then closes, so no key is
//! in an argument, the environment or a file: the key that tags its kept components, then its
//! project's own key to `conductor`. Each exits once its project has been idle a while, and dies
//! with the supervisor.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Stdio;

use tokio::io::AsyncWriteExt as _;
use tokio::process::{Child, Command};

use super::super::ports::{PortError, Workers};
use crate::keys::{ConductorRoot, Key, ProjectKeys};

pub struct Processes {
    /// The binary each project process runs.
    program: PathBuf,
    /// The main key, of which each project process gets only its project's.
    key: Key,
    /// `sandbox`'s key to `conductor`, of which each project process gets only its project's.
    root: ConductorRoot,
    children: BTreeMap<String, Child>,
}

impl Processes {
    pub const fn new(program: PathBuf, key: Key, root: ConductorRoot) -> Self {
        Self {
            program,
            key,
            root,
            children: BTreeMap::new(),
        }
    }
}

impl Workers for Processes {
    fn running(&mut self) -> BTreeSet<String> {
        // A process that exited, or whose state cannot be read, is forgotten, so its project can
        // be started again.
        self.children
            .retain(|_, child| matches!(child.try_wait(), Ok(None)));
        self.children.keys().cloned().collect()
    }

    /// A process whose key cannot be written is killed as it is dropped.
    async fn start(&mut self, project: &str) -> Result<(), PortError> {
        let failed = |error: &dyn std::fmt::Display| {
            PortError(format!("the process of {project} did not start: {error}"))
        };
        let mut child = Command::new(&self.program)
            .arg("project")
            .arg(project)
            .stdin(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| failed(&error))?;
        let mut input = child
            .stdin
            .take()
            .ok_or_else(|| failed(&"it has no standard input"))?;
        let keys = ProjectKeys {
            kept: self.key.of_project(project),
            conductor: self.root.of_project(project),
        };
        input
            .write_all(&keys.bytes())
            .await
            .map_err(|error| failed(&error))?;
        drop(input);
        self.children.insert(project.to_owned(), child);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::KEY_BYTES;

    const FIRST: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
    const SECOND: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

    fn main_key() -> Key {
        Key::read(&[3; KEY_BYTES][..]).unwrap()
    }

    fn root() -> ConductorRoot {
        ConductorRoot::new("sandbox-work-key").unwrap()
    }

    fn processes(program: PathBuf) -> Processes {
        Processes::new(program, main_key(), root())
    }

    /// A shell script running `script`, standing in for `sandbox project <id>`: `$1` is `project`
    /// and `$2` the id.
    fn stand_in(name: &str, script: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("xor-supervisor-test-{name}.sh"));
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::process::Command::new("chmod")
            .arg("+x")
            .arg(&path)
            .status()
            .unwrap();
        path
    }

    #[tokio::test]
    async fn each_project_runs_in_a_process_of_its_own() {
        let mut processes = processes(stand_in("sleep", "sleep 30"));
        processes.start(FIRST).await.unwrap();
        processes.start(SECOND).await.unwrap();
        let ids: Vec<Option<u32>> = processes.children.values().map(Child::id).collect();
        assert_eq!(ids.len(), 2);
        assert_ne!(ids[0], ids[1], "two projects share a process");
        assert_eq!(
            processes.running(),
            BTreeSet::from([FIRST.to_owned(), SECOND.to_owned()])
        );
    }

    #[tokio::test]
    async fn a_process_that_exited_is_forgotten() {
        let mut processes = processes(stand_in("exit", "exit 0"));
        processes.start(FIRST).await.unwrap();
        processes
            .children
            .get_mut(FIRST)
            .unwrap()
            .wait()
            .await
            .unwrap();
        assert_eq!(processes.running(), BTreeSet::new());
    }

    /// What a project process received: its standard input, its arguments and its environment,
    /// each written by the stand-in into `folder`.
    fn received(folder: &std::path::Path, name: &str) -> Vec<u8> {
        std::fs::read(folder.join(name)).unwrap()
    }

    #[tokio::test]
    async fn the_keys_reach_a_project_process_only_on_its_standard_input() {
        let folder = std::env::temp_dir().join(format!("xor-processes-key-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let script = format!(
            "cat > {0}/input; echo \"$*\" > {0}/arguments; env > {0}/environment",
            folder.display()
        );
        let mut processes = processes(stand_in("key", &script));
        processes.start(FIRST).await.unwrap();
        processes
            .children
            .get_mut(FIRST)
            .unwrap()
            .wait()
            .await
            .unwrap();
        let (kept, conductor) = (main_key().of_project(FIRST), root().of_project(FIRST));
        let mut input = kept.bytes().to_vec();
        input.extend_from_slice(conductor.bytes());
        assert_eq!(received(&folder, "input"), input);
        assert_eq!(
            received(&folder, "arguments"),
            format!("project {FIRST}\n").as_bytes()
        );
        let environment = received(&folder, "environment");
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
    }
}
