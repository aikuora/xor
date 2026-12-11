//! In a clean clone, the README's setup and check commands pass, and the check runs every check of
//! the limits, the devtools, the Rust standards and the architecture rules, changed or not.

mod common;

use std::fs;

use anyhow::{Context, Result, ensure};
use common::{RepositoryClone, command, run_success};
use serde_json::Value;

const README: &str = "README.md";
const SETUP_COMMAND: &str = "proto install && moon run repo:setup";
const CHECK_COMMAND: &str = "moon run repo:check";
const RUN_REPORT: &str = ".moon/cache/runReport.json";
const PROJECT: &str = "repo";
const PASSED: &str = "passed";
const TARGET_POINTER: &str = "/node/params/target";

const CHECK_TASKS: [&str; 15] = [
    "format-check",
    "clippy",
    "deny",
    "filesize",
    "reasons",
    "lint-config",
    "complexity",
    "duplication",
    "osv",
    "secrets",
    "links",
    "diagrams",
    "workflows",
    "test",
    "catalog",
];

#[test]
fn readme_setup_and_check_pass_in_a_clean_clone_and_run_every_check() -> Result<()> {
    let clone = RepositoryClone::create("clean-clone")?;
    let readme = fs::read_to_string(clone.path().join(README)).context("reading README.md")?;
    for documented in [SETUP_COMMAND, CHECK_COMMAND] {
        ensure!(
            readme.lines().any(|line| line.trim() == documented),
            "README.md must give `{documented}` as a command on its own line"
        );
    }
    // The catalog check runs PostgreSQL in Colima; without it the check cannot pass.
    run_success(command("docker", clone.path()).arg("info"))?;
    run_success(command("sh", clone.path()).args(["-c", SETUP_COMMAND]))?;
    run_success(command("sh", clone.path()).args(["-c", CHECK_COMMAND]))?;

    let report: Value = serde_json::from_str(
        &fs::read_to_string(clone.path().join(RUN_REPORT)).context("reading moon's run report")?,
    )?;
    let passed = passed_targets(&report);
    let not_run: Vec<&str> = CHECK_TASKS
        .into_iter()
        .filter(|task| !passed.contains(&format!("{PROJECT}:{task}").as_str()))
        .collect();
    ensure!(
        not_run.is_empty(),
        "the check command did not run and pass these tasks: {not_run:?}"
    );
    Ok(())
}

fn passed_targets(report: &Value) -> Vec<&str> {
    report
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|action| action.get("status").and_then(Value::as_str) == Some(PASSED))
        .filter_map(|action| action.pointer(TARGET_POINTER).and_then(Value::as_str))
        .collect()
}
