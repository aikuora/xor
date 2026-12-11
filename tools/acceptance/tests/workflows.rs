//! The pull-request, push-to-`main` and nightly workflows: their jobs, triggers, runners, time-outs,
//! cancellation and cache; actionlint accepts them; and `act` runs every pull-request job on a change
//! to the Rust code and to the fixture migrations, with none skipped.

mod common;

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use common::{RepositoryClone, command, repository_root, run_success};
use serde_json::{Value, json};

const WORKFLOWS: &str = ".github/workflows";
const PULL_REQUEST: &str = "pull-request.yml";
const MAIN: &str = "main.yml";
const NIGHTLY: &str = "nightly.yml";

const ARM_RUNNER: &str = "ubuntu-24.04-arm";
const SLIM_RUNNER: &str = "ubuntu-slim";
const PULL_REQUEST_JOBS: [(&str, &str); 4] = [
    ("catalog", ARM_RUNNER),
    ("checks", ARM_RUNNER),
    ("documents", SLIM_RUNNER),
    ("workflows", SLIM_RUNNER),
];
const PULL_REQUEST_MINUTES: u32 = 20;
const MAIN_MINUTES: u32 = 20;
const NIGHTLY_MINUTES: u32 = 45;

const RUST_CACHE: &str = "Swatinem/rust-cache@";
const SAVING_CACHE: &str = "actions/cache@";
const COMMIT_SHA_LENGTH: usize = 40;

const ACT_IMAGE: &str = "catthehacker/ubuntu:act-24.04";
const ACT_ARCHITECTURE: &str = "linux/arm64";
const CHANGE_BRANCH: &str = "acceptance/rust-and-migration-change";
const RUST_FILE: &str = "tools/checks/src/main.rs";
const FIXTURE_MIGRATION: &str =
    "tools/checks/tests/fixtures/catalog/pass/services/conductor/migrations/0003_action_record.sql";
const RUST_CHANGE: &str = "\n// Changed so the Rust jobs have work.\n";
const MIGRATION_CHANGE: &str = "\n-- Changed so the catalog job has work.\n";
const SUCCEEDED: &str = "success";
const CATALOG_JOB: &str = "catalog";
const CATALOG_STEP: &str = "moon ci repo:catalog";

#[test]
fn actionlint_accepts_every_workflow() -> Result<()> {
    let root = repository_root();
    let mut actionlint = command("actionlint", &root);
    for file in [PULL_REQUEST, MAIN, NIGHTLY] {
        let path = Path::new(WORKFLOWS).join(file);
        ensure!(root.join(&path).is_file(), "{} must exist", path.display());
        actionlint.arg(path);
    }
    run_success(&mut actionlint)?;
    Ok(())
}

#[test]
fn pull_request_workflow_runs_its_four_jobs_on_their_runners_within_20_minutes() -> Result<()> {
    let workflow = read_workflow(PULL_REQUEST)?;
    ensure!(
        triggers(&workflow) == ["pull_request"],
        "only pull requests start it"
    );
    let jobs = jobs(&workflow)?;
    let expected: Vec<&str> = PULL_REQUEST_JOBS.iter().map(|(job, _)| *job).collect();
    ensure!(
        jobs.keys().map(String::as_str).eq(expected.iter().copied()),
        "its jobs must be exactly {expected:?}, found {:?}",
        jobs.keys()
    );
    for (job, runner) in PULL_REQUEST_JOBS {
        assert_runner_and_minutes(&jobs, job, runner, PULL_REQUEST_MINUTES)?;
    }
    let runs = |job: &str, task: &str| jobs.get(job).is_some_and(|text| text.contains(task));
    ensure!(runs("checks", "moon ci"), "`checks` must run `moon ci`");
    ensure!(
        runs("catalog", "catalog"),
        "`catalog` must run the catalog task"
    );
    ensure!(
        runs("documents", "links") && runs("documents", "diagrams"),
        "`documents` must run the links and diagrams tasks"
    );
    ensure!(
        runs("workflows", "workflows"),
        "`workflows` must run the workflows task"
    );
    Ok(())
}

#[test]
fn pull_request_workflow_restores_the_rust_cache_and_never_saves_it() -> Result<()> {
    let workflow = read_workflow(PULL_REQUEST)?;
    let jobs = jobs(&workflow)?;
    for job in ["checks", "catalog"] {
        let restores = jobs
            .get(job)
            .is_some_and(|text| !rust_cache_steps(text).is_empty());
        ensure!(restores, "`{job}` must restore the Rust cache");
    }
    for (job, text) in &jobs {
        for step in rust_cache_steps(text) {
            ensure!(
                cache_save_setting(&step).as_deref() == Some("false"),
                "`{job}` must set `save-if: false` on the Rust cache"
            );
        }
        ensure!(
            !text.contains(SAVING_CACHE),
            "`{job}` must not use a cache action that saves"
        );
    }
    Ok(())
}

#[test]
fn main_workflow_saves_the_rust_cache_on_push_to_main_within_20_minutes() -> Result<()> {
    let workflow = read_workflow(MAIN)?;
    ensure!(triggers(&workflow) == ["push"], "only pushes start it");
    let push = value(&value(&workflow, "on").unwrap_or_default(), "push").unwrap_or_default();
    ensure!(
        list(&value(&push, "branches").unwrap_or_default()) == ["main"],
        "only pushes to `main` start it"
    );
    let jobs = jobs(&workflow)?;
    ensure!(!jobs.is_empty(), "it must have a job");
    for job in jobs.keys() {
        assert_runner_and_minutes(&jobs, job, ARM_RUNNER, MAIN_MINUTES)?;
    }
    let saves = jobs
        .values()
        .flat_map(|text| rust_cache_steps(text))
        .any(|step| cache_save_setting(&step).is_none_or(|setting| setting == "true"));
    ensure!(saves, "a job must save the Rust cache");
    Ok(())
}

#[test]
fn nightly_workflow_runs_every_task_and_coverage_within_45_minutes() -> Result<()> {
    let workflow = read_workflow(NIGHTLY)?;
    let triggers = triggers(&workflow);
    ensure!(
        triggers.iter().any(|trigger| trigger == "schedule")
            && triggers
                .iter()
                .all(|trigger| trigger == "schedule" || trigger == "workflow_dispatch"),
        "a schedule starts it, found {triggers:?}"
    );
    let on = value(&workflow, "on").unwrap_or_default();
    ensure!(
        value(&on, "schedule").is_some_and(|schedule| schedule.contains("cron")),
        "its schedule must have a cron"
    );
    let jobs = jobs(&workflow)?;
    ensure!(!jobs.is_empty(), "it must have a job");
    for job in jobs.keys() {
        assert_runner_and_minutes(&jobs, job, ARM_RUNNER, NIGHTLY_MINUTES)?;
    }
    ensure!(
        workflow.contains("--force"),
        "it must run every task with `--force`"
    );
    ensure!(
        workflow.contains("llvm-cov"),
        "it must measure coverage with cargo-llvm-cov"
    );
    Ok(())
}

#[test]
fn every_workflow_cancels_the_run_it_replaces() -> Result<()> {
    for file in [PULL_REQUEST, MAIN, NIGHTLY] {
        let workflow = read_workflow(file)?;
        let concurrency = value(&workflow, "concurrency").unwrap_or_default();
        let group = value(&concurrency, "group").unwrap_or_default();
        ensure!(
            group.contains("github.workflow") && group.contains("github.ref"),
            "{file}: its concurrency group must be per workflow and ref, found {group:?}"
        );
        ensure!(
            value(&concurrency, "cancel-in-progress").as_deref() == Some("true"),
            "{file}: it must cancel the run in progress"
        );
    }
    Ok(())
}

#[test]
fn every_action_is_pinned_by_commit() -> Result<()> {
    for file in [PULL_REQUEST, MAIN, NIGHTLY] {
        let workflow = read_workflow(file)?;
        for action in used_actions(&workflow) {
            let pinned = action
                .rsplit_once('@')
                .is_some_and(|(_, reference)| is_commit_sha(reference));
            ensure!(pinned, "{file}: `{action}` must be pinned by a full commit");
        }
    }
    Ok(())
}

#[test]
fn act_runs_every_pull_request_job_on_a_rust_and_migration_change() -> Result<()> {
    let clone = RepositoryClone::create("act")?;
    let event = commit_rust_and_migration_change(&clone)?;
    let event_path = clone.path().with_file_name("pull-request-event.json");
    fs::write(&event_path, serde_json::to_string_pretty(&event)?)?;
    let workflow = Path::new(WORKFLOWS).join(PULL_REQUEST);
    let outcome = run_success(
        command("act", clone.path())
            .args(["pull_request", "--json", "--eventpath"])
            .arg(&event_path)
            .arg("--workflows")
            .arg(&workflow)
            .args(["--platform", &format!("{ARM_RUNNER}={ACT_IMAGE}")])
            .args(["--platform", &format!("{SLIM_RUNNER}={ACT_IMAGE}")])
            .args(["--container-architecture", ACT_ARCHITECTURE]),
    )?;
    let results = act_results(&outcome.stdout);
    for (job, _) in PULL_REQUEST_JOBS {
        let found = results.jobs.get(job);
        ensure!(
            found.map(String::as_str) == Some(SUCCEEDED),
            "act must run `{job}` to success, found {found:?}"
        );
    }
    // A step without a name is named by its script, so this is the catalog step itself and not the
    // step that only asks moon whether the catalog is affected; a skipped step reports `skipped`.
    let catalog_step = results
        .steps
        .get(&(CATALOG_JOB.to_owned(), CATALOG_STEP.to_owned()));
    ensure!(
        catalog_step.map(String::as_str) == Some(SUCCEEDED),
        "the `{CATALOG_JOB}` job must run `{CATALOG_STEP}` to success, since the migration change \
         affects it; found {catalog_step:?}"
    );
    Ok(())
}

fn read_workflow(file: &str) -> Result<String> {
    let path = repository_root().join(WORKFLOWS).join(file);
    fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))
}

fn jobs(workflow: &str) -> Result<BTreeMap<String, String>> {
    let jobs = value(workflow, "jobs").context("the workflow must have jobs")?;
    Ok(entries(&jobs).into_iter().collect())
}

fn triggers(workflow: &str) -> Vec<String> {
    let on = value(workflow, "on").unwrap_or_default();
    if on.contains('\n') {
        entries(&on)
            .into_iter()
            .map(|(trigger, _)| trigger)
            .collect()
    } else {
        list(&on)
    }
}

fn assert_runner_and_minutes(
    jobs: &BTreeMap<String, String>,
    job: &str,
    runner: &str,
    minutes: u32,
) -> Result<()> {
    let text = jobs
        .get(job)
        .with_context(|| format!("job `{job}` is missing"))?;
    let runs_on = value(text, "runs-on").unwrap_or_default();
    ensure!(
        runs_on == runner,
        "`{job}` must run on {runner}, found {runs_on:?}"
    );
    let timeout = value(text, "timeout-minutes").unwrap_or_default();
    ensure!(
        timeout.parse::<u32>().ok() == Some(minutes),
        "`{job}` must time out after {minutes} minutes, found {timeout:?}"
    );
    Ok(())
}

fn rust_cache_steps(job: &str) -> Vec<String> {
    items(&value(job, "steps").unwrap_or_default())
        .into_iter()
        .filter(|step| value(step, "uses").is_some_and(|action| action.starts_with(RUST_CACHE)))
        .collect()
}

fn cache_save_setting(step: &str) -> Option<String> {
    value(&value(step, "with")?, "save-if")
}

fn used_actions(workflow: &str) -> Vec<String> {
    workflow
        .lines()
        .filter_map(|line| {
            line.trim_start()
                .trim_start_matches("- ")
                .strip_prefix("uses:")
        })
        .map(scalar)
        .filter(|action| !action.starts_with("./") && !action.starts_with("docker://"))
        .collect()
}

fn is_commit_sha(reference: &str) -> bool {
    reference.len() == COMMIT_SHA_LENGTH && reference.chars().all(|c| c.is_ascii_hexdigit())
}

fn commit_rust_and_migration_change(clone: &RepositoryClone) -> Result<Value> {
    let git = |arguments: &[&str]| -> Result<String> {
        let outcome = run_success(command("git", clone.path()).args(arguments))?;
        Ok(outcome.stdout.trim().to_owned())
    };
    let base_ref = git(&["rev-parse", "--abbrev-ref", "HEAD"])?;
    let base_sha = git(&["rev-parse", "HEAD"])?;
    git(&["switch", "--quiet", "--create", CHANGE_BRANCH])?;
    for (path, addition) in [
        (RUST_FILE, RUST_CHANGE),
        (FIXTURE_MIGRATION, MIGRATION_CHANGE),
    ] {
        let file = clone.path().join(path);
        let mut text = fs::read_to_string(&file).with_context(|| format!("reading {path}"))?;
        text.push_str(addition);
        fs::write(&file, text)?;
    }
    git(&["add", RUST_FILE, FIXTURE_MIGRATION])?;
    git(&[
        "-c",
        "user.name=Acceptance Test",
        "-c",
        "user.email=acceptance@example.invalid",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "--quiet",
        "--no-verify",
        "--message",
        "test: change the Rust code and a fixture migration",
    ])?;
    let head_sha = git(&["rev-parse", "HEAD"])?;
    Ok(json!({
        "pull_request": {
            "number": 1,
            "head": { "ref": CHANGE_BRANCH, "sha": head_sha },
            "base": { "ref": base_ref, "sha": base_sha }
        }
    }))
}

// act's JSON log has one object per line; a step's last line carries its `stepResult` and a job's
// last line its `jobResult`.
struct ActResults {
    jobs: BTreeMap<String, String>,
    steps: BTreeMap<(String, String), String>,
}

fn act_results(log: &str) -> ActResults {
    let mut results = ActResults {
        jobs: BTreeMap::new(),
        steps: BTreeMap::new(),
    };
    for entry in log
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
    {
        let text = |field: &str| entry.get(field).and_then(Value::as_str);
        let Some(job) = text("jobID").or_else(|| text("job")) else {
            continue;
        };
        if let Some(result) = text("jobResult") {
            results.jobs.insert(job.to_owned(), result.to_owned());
        }
        if let (Some(step), Some(result)) = (text("step"), text("stepResult")) {
            let key = (job.to_owned(), step.trim().to_owned());
            results.steps.insert(key, result.to_owned());
        }
    }
    results
}

// The workflow files are read as indented text: a mapping's keys sit at its smallest indentation,
// and a key's value is either the rest of its line or the more indented lines below it.

fn is_significant(line: &str) -> bool {
    let trimmed = line.trim();
    !trimmed.is_empty() && !trimmed.starts_with('#')
}

fn indentation(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn block_indentation(block: &str) -> Option<usize> {
    block
        .lines()
        .filter(|line| is_significant(line))
        .map(indentation)
        .min()
}

fn entries(block: &str) -> Vec<(String, String)> {
    let Some(base) = block_indentation(block) else {
        return Vec::new();
    };
    let lines: Vec<&str> = block.lines().collect();
    let mut found = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if !is_significant(line) || indentation(line) != base || line.trim_start().starts_with('-')
        {
            continue;
        }
        let Some((key, rest)) = line.trim().split_once(':') else {
            continue;
        };
        let inline = scalar(rest);
        let nested = nested_lines(&lines[index + 1..], base);
        let is_block_scalar = inline.starts_with('|') || inline.starts_with('>');
        let value = if inline.is_empty() || is_block_scalar {
            nested
        } else {
            inline
        };
        found.push((scalar(key), value));
    }
    found
}

fn nested_lines(lines: &[&str], base: usize) -> String {
    lines
        .iter()
        .take_while(|line| !is_significant(line) || indentation(line) > base)
        .fold(String::new(), |mut nested, line| {
            nested.push_str(line);
            nested.push('\n');
            nested
        })
}

fn value(block: &str, key: &str) -> Option<String> {
    entries(block)
        .into_iter()
        .find(|(found, _)| found == key)
        .map(|(_, value)| value)
}

// Each `- ` item of a sequence, with its dash turned into indentation so it reads as a mapping.
fn items(block: &str) -> Vec<String> {
    let Some(base) = block_indentation(block) else {
        return Vec::new();
    };
    let mut found: Vec<String> = Vec::new();
    for line in block.lines() {
        let starts_item =
            is_significant(line) && indentation(line) == base && line.trim_start().starts_with('-');
        if starts_item {
            found.push(format!("{}\n", line.replacen('-', " ", 1)));
        } else if let Some(item) = found.last_mut() {
            item.push_str(line);
            item.push('\n');
        }
    }
    found
}

fn list(text: &str) -> Vec<String> {
    let trimmed = text.trim();
    if let Some(inner) = trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
    {
        return inner
            .split(',')
            .map(scalar)
            .filter(|item| !item.is_empty())
            .collect();
    }
    if trimmed.starts_with('-') {
        return items(text).iter().map(|item| scalar(item)).collect();
    }
    vec![scalar(trimmed)]
        .into_iter()
        .filter(|item| !item.is_empty())
        .collect()
}

fn scalar(text: &str) -> String {
    let without_comment = text.split_once(" #").map_or(text, |(before, _)| before);
    without_comment
        .trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .to_owned()
}
