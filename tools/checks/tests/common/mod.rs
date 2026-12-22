//! Runs the `checks` binary over a temporary copy of a fixture repository root.

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};

// Added from the repository's own root, so each fixture proves the real configuration and not a
// copy of it. A fixture whose planted violation lives in one of these files keeps its own.
const SHARED_CONFIGURATION: [&str; 4] = [
    "clippy.toml",
    "deny.toml",
    "rust-toolchain.toml",
    ".jscpd.json",
];

const MANIFEST: &str = "Cargo.toml";
const WORKSPACE_LINTS_HEADER: &str = "[workspace.lints";

// A check that asks a service over the network runs its client from the PATH; the programs in
// this folder of a check's fixtures answer in the service's place, ahead of the real ones.
const STAND_INS: &str = "stand-ins";

const EXIT_PASSED: i32 = 0;
const EXIT_VIOLATIONS: i32 = 1;

static NEXT_COPY: AtomicU64 = AtomicU64::new(0);

/// The violation a `fail-*` fixture plants, as the binary must report it.
pub struct Expected {
    pub rule: &'static str,
    pub path: Option<&'static str>,
    pub line: Option<u32>,
    pub mentions: Option<&'static str>,
}

impl Expected {
    fn matches(&self, violation: &Violation) -> bool {
        violation.rule == self.rule
            && self.path.is_none_or(|path| violation.path.contains(path))
            && self.line.is_none_or(|line| violation.line == line)
            && self
                .mentions
                .is_none_or(|mentioned| violation.text.contains(mentioned))
    }
}

impl fmt::Display for Expected {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "rule `{}`, path {:?}, line {:?}, mentioning {:?}",
            self.rule, self.path, self.line, self.mentions
        )
    }
}

pub fn assert_passes(check: &str, case: &str) -> Result<()> {
    assert_passes_after(check, case, |_| Ok(()))
}

/// As [`assert_passes`], once `prepare` has changed the fixture's copy, such as by giving it a git
/// history, which a fixture cannot hold.
pub fn assert_passes_after(
    check: &str,
    case: &str,
    prepare: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let run = run_after(check, case, prepare)?;
    ensure!(
        run.exit_code == Some(EXIT_PASSED) && run.violations.is_empty(),
        "`checks {check}` must pass on fixture `{case}`\n{run}"
    );
    Ok(())
}

pub fn assert_fails(check: &str, case: &str, expected: &Expected) -> Result<()> {
    assert_fails_after(check, case, expected, |_| Ok(()))
}

/// As [`assert_fails`], once `prepare` has changed the fixture's copy.
pub fn assert_fails_after(
    check: &str,
    case: &str,
    expected: &Expected,
    prepare: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let run = run_after(check, case, prepare)?;
    ensure!(
        run.exit_code == Some(EXIT_VIOLATIONS),
        "`checks {check}` must exit {EXIT_VIOLATIONS} on fixture `{case}`\n{run}"
    );
    ensure!(
        run.violations
            .iter()
            .any(|violation| expected.matches(violation)),
        "`checks {check}` must report {expected} on fixture `{case}`\n{run}"
    );
    Ok(())
}

struct Violation {
    path: String,
    line: u32,
    rule: String,
    text: String,
}

// A violation is printed as `path:line: rule: message`.
fn parse_violation(text: &str) -> Option<Violation> {
    let mut parts = text.splitn(3, ": ");
    let location = parts.next()?;
    let rule = parts.next()?;
    parts.next()?;
    let (path, line) = location.rsplit_once(':')?;
    Some(Violation {
        path: path.to_owned(),
        line: line.parse().ok()?,
        rule: rule.to_owned(),
        text: text.to_owned(),
    })
}

pub struct CheckRun {
    pub exit_code: Option<i32>,
    stdout: String,
    pub stderr: String,
    violations: Vec<Violation>,
}

impl CheckRun {
    fn from_output(output: &Output) -> Self {
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let violations = stdout.lines().filter_map(parse_violation).collect();
        Self {
            exit_code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            stdout,
            violations,
        }
    }
}

impl fmt::Display for CheckRun {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "exit code: {:?}\n--- stdout\n{}\n--- stderr\n{}",
            self.exit_code, self.stdout, self.stderr
        )
    }
}

/// Runs `checks <check>` on a copy of the fixture `case`, once `prepare` has changed the copy.
pub fn run_after(
    check: &str,
    case: &str,
    prepare: impl FnOnce(&Path) -> Result<()>,
) -> Result<CheckRun> {
    let copy = FixtureCopy::create(check, case)?;
    prepare(&copy.root).with_context(|| format!("preparing fixture `{case}`"))?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_checks"));
    // Started from outside the fixture, since the binary must judge `<root>` from anywhere.
    command
        .arg(check)
        .arg(&copy.root)
        .current_dir(std::env::temp_dir());
    let stand_ins = fixtures(check).join(STAND_INS);
    if stand_ins.is_dir() {
        command.env("PATH", path_with_first(&stand_ins)?);
    }
    let output = command
        .output()
        .with_context(|| format!("starting `checks {check}` on fixture `{case}`"))?;
    Ok(CheckRun::from_output(&output))
}

fn fixtures(check: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(check)
}

fn path_with_first(folder: &Path) -> Result<OsString> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let folders = std::iter::once(folder.to_path_buf()).chain(std::env::split_paths(&path));
    std::env::join_paths(folders).context("putting the stand-ins on the PATH")
}

pub fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

struct FixtureCopy {
    root: PathBuf,
}

impl FixtureCopy {
    fn create(check: &str, case: &str) -> Result<Self> {
        let source = fixtures(check).join(case);
        ensure!(
            source.is_dir(),
            "fixture {} does not exist",
            source.display()
        );
        let copy = Self {
            root: unique_directory(&format!("{check}-{case}"))?,
        };
        copy_tree(&source, &copy.root)?;
        add_shared_configuration(&copy.root)?;
        Ok(copy)
    }
}

impl Drop for FixtureCopy {
    fn drop(&mut self) {
        let removal = fs::remove_dir_all(&self.root);
        // A second panic while a failed assertion unwinds would abort and hide that failure.
        if let Err(error) = removal
            && !thread::panicking()
        {
            panic!("removing {}: {error}", self.root.display());
        }
    }
}

fn unique_directory(label: &str) -> Result<PathBuf> {
    let started = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let sequence = NEXT_COPY.fetch_add(1, Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!(
        "xor-checks-{label}-{}-{started}-{sequence}",
        std::process::id()
    ));
    fs::create_dir(&path).with_context(|| format!("creating {}", path.display()))?;
    Ok(path)
}

fn copy_tree(source: &Path, target: &Path) -> Result<()> {
    for entry in fs::read_dir(source).with_context(|| format!("reading {}", source.display()))? {
        let entry = entry?;
        let destination = target.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir(&destination)?;
            copy_tree(&entry.path(), &destination)?;
        } else {
            fs::copy(entry.path(), &destination)
                .with_context(|| format!("copying {}", entry.path().display()))?;
        }
    }
    Ok(())
}

fn add_shared_configuration(root: &Path) -> Result<()> {
    let repository = repository_root();
    for name in SHARED_CONFIGURATION {
        let target = root.join(name);
        if !target.exists() {
            fs::copy(repository.join(name), &target)
                .with_context(|| format!("adding the repository's {name}"))?;
        }
    }
    let manifest = root.join(MANIFEST);
    if manifest.exists() {
        let lints = workspace_lints(
            &fs::read_to_string(repository.join(MANIFEST))
                .context("reading the repository's Cargo.toml")?,
        )?;
        let mut text = fs::read_to_string(&manifest)?;
        text.push('\n');
        text.push_str(&lints);
        fs::write(&manifest, text)?;
    }
    Ok(())
}

// Keeps every `[workspace.lints...]` table of the root manifest, each up to the next table header.
fn workspace_lints(manifest: &str) -> Result<String> {
    let mut lints = String::new();
    let mut inside = false;
    for line in manifest.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('[') {
            inside = trimmed.starts_with(WORKSPACE_LINTS_HEADER);
        }
        if inside {
            lints.push_str(line);
            lints.push('\n');
        }
    }
    ensure!(
        !lints.is_empty(),
        "the repository's Cargo.toml has no [workspace.lints] table"
    );
    Ok(lints)
}
