//! Project processes: this same binary, run as `sandbox project <id>`, each under a user of its own,
//! whose uid and gid no other process ever had, set through `std`'s `CommandExt::uid` and `gid`,
//! which also drop the supplementary groups, so it holds no capability and the kernel refuses it
//! the memory, environment and tracing of every other process. It gets only the settings a project
//! process reads, a home of its own user, and its project's keys on its standard input, which then
//! closes, so no key is in an argument, the environment or a file: the key that tags its kept
//! components, then its project's own key to `conductor`. At each start the project's kept folder
//! is given to that user, with mode 0700. Each exits once its project has been idle a while, and
//! its home is removed once it exited.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{DirBuilder, Permissions};
use std::io;
use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _, lchown};
use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::io::AsyncWriteExt as _;
use tokio::process::{Child, Command};

use super::super::ports::{PortError, Workers};
use crate::keys::{ConductorRoot, Key, ProjectKeys};

/// A kept folder's and a home's mode: its user's alone.
const OWN: u32 = 0o700;

/// Where project processes live: each project's kept folder in `compiled`, each process's home in
/// `homes`, and the settings each one reads, the only ones it is passed.
pub struct Lodging {
    pub compiled: PathBuf,
    pub homes: PathBuf,
    pub settings: Vec<(String, String)>,
}

/// A project process that was started, and its home.
struct Started {
    child: Child,
    home: PathBuf,
}

pub struct Processes {
    /// The binary each project process runs.
    program: PathBuf,
    /// The main key, of which each project process gets only its project's.
    key: Key,
    /// `sandbox`'s key to `conductor`, of which each project process gets only its project's.
    root: ConductorRoot,
    lodging: Lodging,
    /// The uid and gid of each process to start, each given once.
    users: Box<dyn Iterator<Item = (u32, u32)> + Send + Sync>,
    children: BTreeMap<String, Started>,
}

impl Processes {
    pub fn new(
        program: PathBuf,
        (key, root): (Key, ConductorRoot),
        lodging: Lodging,
        users: impl Iterator<Item = (u32, u32)> + Send + Sync + 'static,
    ) -> Self {
        Self {
            program,
            key,
            root,
            lodging,
            users: Box::new(users),
            children: BTreeMap::new(),
        }
    }

    /// The command of `project`'s process, under the uid and gid `user`, at home in `home`.
    fn command(&self, project: &str, (uid, gid): (u32, u32), home: &Path) -> Command {
        let mut command = Command::new(&self.program);
        command
            .arg("project")
            .arg(project)
            .env_clear()
            .envs(
                self.lodging
                    .settings
                    .iter()
                    .map(|(name, value)| (name, value)),
            )
            .env("HOME", home)
            .env("TMPDIR", home)
            .current_dir(home)
            .uid(uid)
            .gid(gid)
            .stdin(Stdio::piped())
            .kill_on_drop(true);
        command
    }

    /// Starts `project`'s process under `user`, in `home`, and writes its keys to it.
    async fn started(&self, project: &str, user: (u32, u32), home: &Path) -> io::Result<Child> {
        own(&self.lodging.compiled.join(project), user)?;
        let mut child = self.command(project, user, home).spawn()?;
        let mut input = child
            .stdin
            .take()
            .ok_or_else(|| io::Error::other("it has no standard input"))?;
        let keys = ProjectKeys {
            kept: self.key.of_project(project),
            conductor: self.root.of_project(project),
        };
        input.write_all(&keys.bytes()).await?;
        drop(input);
        Ok(child)
    }
}

/// Gives the folder at `path` to the uid and gid `user`, with mode 0700, made when it is missing:
/// only the folder, never what it holds, so no file a process left in it is given away, and never
/// a link.
fn own(path: &Path, (uid, gid): (u32, u32)) -> io::Result<()> {
    match DirBuilder::new().mode(OWN).create(path) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if !std::fs::symlink_metadata(path)?.is_dir() {
                return Err(io::Error::other("it is not a folder"));
            }
        }
        made => made?,
    }
    lchown(path, Some(uid), Some(gid))?;
    std::fs::set_permissions(path, Permissions::from_mode(OWN))
}

impl Workers for Processes {
    fn running(&mut self) -> BTreeSet<String> {
        // A process that exited, or whose state cannot be read, is forgotten, so its project can
        // be started again, and its home goes with it.
        self.children.retain(|_, started| {
            let runs = matches!(started.child.try_wait(), Ok(None));
            if !runs {
                // A home that cannot be removed now goes with every other at the next start.
                let _removed = std::fs::remove_dir_all(&started.home);
            }
            runs
        });
        self.children.keys().cloned().collect()
    }

    /// A process whose keys cannot be written reads fewer than its keys and exits on its own, since
    /// the main process, without `KILL`, cannot signal another user's process; its home is removed.
    async fn start(&mut self, project: &str) -> Result<(), PortError> {
        let failed = |error: &dyn std::fmt::Display| {
            PortError(format!("the process of {project} did not start: {error}"))
        };
        let user = self
            .users
            .next()
            .ok_or_else(|| failed(&"no user is left"))?;
        let home = self.lodging.homes.join(user.0.to_string());
        own(&home, user).map_err(|error| failed(&error))?;
        match self.started(project, user, &home).await {
            Ok(child) => {
                self.children
                    .insert(project.to_owned(), Started { child, home });
                Ok(())
            }
            Err(error) => {
                // The home is new and holds nothing yet but what the process wrote.
                let _removed = std::fs::remove_dir_all(&home);
                Err(failed(&error))
            }
        }
    }
}

#[cfg(test)]
mod tests;
