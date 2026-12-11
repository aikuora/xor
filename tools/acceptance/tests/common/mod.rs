//! A clean clone of the repository in a temporary folder, and commands run in it without the test
//! runner's own environment.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};

// Set for this process by cargo, nextest, moon, rustup or a git hook. A clone on the founder's Mac
// would not see them, and some (a pinned toolchain, a nextest profile, a git directory) would make
// the commands judge this checkout instead of the clone.
const RUNNER_VARIABLE_PREFIXES: [&str; 6] = [
    "CARGO",
    "__CARGO",
    "NEXTEST",
    "MOON_",
    "GIT_",
    "RUSTUP_TOOLCHAIN",
];
const KEPT_VARIABLES: [&str; 1] = ["CARGO_HOME"];
const PROTO_PREFIX: &str = "PROTO_";
const PINNED_VERSION_SUFFIX: &str = "_VERSION";
const CLONE_FOLDER: &str = "xor";

static NEXT_SCRATCH: AtomicU64 = AtomicU64::new(0);

pub fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A clone of the repository's current branch, removed with its temporary folder when dropped.
pub struct RepositoryClone {
    scratch: PathBuf,
    path: PathBuf,
}

impl RepositoryClone {
    pub fn create(label: &str) -> Result<Self> {
        let scratch = unique_directory(label)?;
        let clone = Self {
            path: scratch.join(CLONE_FOLDER),
            scratch,
        };
        run_success(
            command("git", &clone.scratch)
                .args(["clone", "--quiet", "--no-local"])
                .arg(repository_root())
                .arg(&clone.path),
        )?;
        Ok(clone)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for RepositoryClone {
    fn drop(&mut self) {
        let removal = fs::remove_dir_all(&self.scratch);
        // A second panic while a failed assertion unwinds would abort and hide that failure.
        if let Err(error) = removal
            && !thread::panicking()
        {
            panic!("removing {}: {error}", self.scratch.display());
        }
    }
}

fn unique_directory(label: &str) -> Result<PathBuf> {
    let started = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let sequence = NEXT_SCRATCH.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "xor-acceptance-{label}-{}-{started}-{sequence}",
        std::process::id()
    ));
    fs::create_dir(&path).with_context(|| format!("creating {}", path.display()))?;
    Ok(path)
}

fn is_runner_variable(name: &str) -> bool {
    let pinned_by_proto = name.starts_with(PROTO_PREFIX) && name.ends_with(PINNED_VERSION_SUFFIX);
    let set_by_runner = RUNNER_VARIABLE_PREFIXES
        .iter()
        .any(|prefix| name.starts_with(prefix));
    (pinned_by_proto || set_by_runner) && !KEPT_VARIABLES.contains(&name)
}

pub fn command(program: &str, directory: &Path) -> Command {
    let mut command = Command::new(program);
    command.current_dir(directory);
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(is_runner_variable) {
            command.env_remove(&name);
        }
    }
    command
}

pub struct Outcome {
    pub description: String,
    pub status: ExitStatus,
    pub stdout: String,
    pub stderr: String,
}

impl Outcome {
    pub fn succeeded(&self) -> bool {
        self.status.success()
    }
}

impl fmt::Display for Outcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}\n{}\n--- stdout\n{}\n--- stderr\n{}",
            self.description, self.status, self.stdout, self.stderr
        )
    }
}

pub fn run(command: &mut Command) -> Result<Outcome> {
    let description = std::iter::once(command.get_program())
        .chain(command.get_args())
        .map(|part| part.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ");
    let output = command
        .output()
        .with_context(|| format!("starting {description}"))?;
    Ok(Outcome {
        description,
        status: output.status,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

pub fn run_success(command: &mut Command) -> Result<Outcome> {
    let outcome = run(command)?;
    ensure!(outcome.succeeded(), "command failed: {outcome}");
    Ok(outcome)
}
