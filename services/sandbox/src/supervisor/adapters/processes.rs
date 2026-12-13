//! Project processes: this same binary, run as `sandbox project <id>`, with the supervisor's own
//! settings. Each exits once its project has been idle a while, and dies with the supervisor.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use tokio::process::{Child, Command};

use super::super::ports::{PortError, Workers};

pub struct Processes {
    /// The binary each project process runs.
    program: PathBuf,
    children: BTreeMap<String, Child>,
}

impl Processes {
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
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

    fn start(&mut self, project: &str) -> Result<(), PortError> {
        let child = Command::new(&self.program)
            .arg("project")
            .arg(project)
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| {
                PortError(format!("the process of {project} did not start: {error}"))
            })?;
        self.children.insert(project.to_owned(), child);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
    const SECOND: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

    /// `sh -c 'sleep 30' project <id>`, standing in for `sandbox project <id>`: `$0` is `project`
    /// and `$1` the id.
    fn stand_in(script: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("xor-supervisor-test-{script}.sh"));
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
        let mut processes = Processes::new(stand_in("sleep 30"));
        processes.start(FIRST).unwrap();
        processes.start(SECOND).unwrap();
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
        let mut processes = Processes::new(stand_in("exit 0"));
        processes.start(FIRST).unwrap();
        processes
            .children
            .get_mut(FIRST)
            .unwrap()
            .wait()
            .await
            .unwrap();
        assert_eq!(processes.running(), BTreeSet::new());
    }
}
