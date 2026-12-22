//! The examples' published ranges: each example has its own version and names a range of
//! `@aikuora/xor` that a published version, asked of a stand-in registry where 0.0.9 and 0.1.0
//! are published, or the SDK's next release satisfies, worked out from a git history each test
//! writes with the repository's own `release-please-config.json`.

mod common;

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};
use common::{Expected, assert_fails, assert_fails_after, assert_passes, assert_passes_after};

const CHECK: &str = "published";
/// An example written for `^0.2.0`, with the manifest at 0.1.0, and no git history yet.
const NEXT_RELEASE: &str = "next-release";
const EXAMPLE: &str = "examples/notes/xor/package.json";
const RELEASED: &str = "sdk-typescript-v0.1.0";
const SDK_FILE: &str = "sdk/typescript/index.ts";
const MANIFEST: &str = ".release-please-manifest.json";
const RELEASING: &str = "{\n  \"sdk/typescript\": \"0.2.0\"\n}\n";

fn fails_in(case: &str, path: &'static str, mentions: &'static str) -> Result<()> {
    assert_fails(
        CHECK,
        case,
        &Expected {
            rule: CHECK,
            path: Some(path),
            line: None,
            mentions: Some(mentions),
        },
    )
}

#[test]
fn passes_when_a_published_version_satisfies_each_range() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn fails_on_an_example_whose_range_no_published_version_satisfies() -> Result<()> {
    fails_in(
        "fail-unpublished-range",
        "examples/planted/xor/package.json",
        "^99.0.0",
    )
}

#[test]
fn fails_on_an_example_that_names_the_workspace_instead_of_a_range() -> Result<()> {
    fails_in(
        "fail-workspace-range",
        "examples/linked/xor/package.json",
        "workspace:*",
    )
}

#[test]
fn fails_on_an_example_without_its_own_version() -> Result<()> {
    fails_in(
        "fail-no-version",
        "examples/unversioned/xor/package.json",
        "no version",
    )
}

#[test]
fn fails_on_an_example_that_names_no_range_of_the_sdk() -> Result<()> {
    fails_in(
        "fail-no-sdk-range",
        "examples/unnamed/xor/package.json",
        "@aikuora/xor",
    )
}

#[test]
fn passes_when_only_the_next_release_satisfies_the_range() -> Result<()> {
    assert_passes_after(CHECK, NEXT_RELEASE, |root| {
        released(root)?;
        commit(root, SDK_FILE, "feat: a feature of the SDK")?;
        commit(root, "README.md", "docs: a page outside the SDK")
    })
}

#[test]
fn fails_when_no_commit_since_the_release_makes_another() -> Result<()> {
    fails_after_commits(
        &[
            ("docs/guide.md", "feat: a feature outside the SDK"),
            ("sdk/typescript/README.md", "docs: a page of the SDK"),
            (SDK_FILE, "refactor: the same SDK, arranged again"),
            (SDK_FILE, "Not a conventional commit"),
        ],
        "no release of it is coming",
    )
}

#[test]
fn fails_when_the_next_release_misses_the_range() -> Result<()> {
    fails_after_commits(
        &[(SDK_FILE, "fix: a bug of the SDK")],
        "nor does its next release, 0.1.1",
    )
}

#[test]
fn passes_on_the_release_pull_request_before_its_tag_exists() -> Result<()> {
    assert_passes_after(CHECK, NEXT_RELEASE, |root| {
        released(root)?;
        fs::write(root.join(MANIFEST), RELEASING)?;
        commit(root, "sdk/typescript/CHANGELOG.md", "chore: release main")
    })
}

#[test]
fn passes_at_the_tag_of_the_release_being_published() -> Result<()> {
    assert_passes_after(CHECK, NEXT_RELEASE, |root| {
        released(root)?;
        fs::write(root.join(MANIFEST), RELEASING)?;
        commit(root, "sdk/typescript/CHANGELOG.md", "chore: release main")?;
        git(root, &["tag", "sdk-typescript-v0.2.0"])
    })
}

#[test]
fn cannot_run_on_a_shallow_clone() -> Result<()> {
    cannot_run(
        |root| {
            released(root)?;
            commit(root, SDK_FILE, "feat: a feature of the SDK")?;
            // A clone of depth 1 records its cut-off commit there, and git reads it as shallow.
            let head = git_output(root, &["rev-parse", "HEAD"])?;
            fs::write(root.join(".git/shallow"), head)?;
            Ok(())
        },
        "shallow",
    )
}

#[test]
fn cannot_run_when_no_tag_of_a_release_is_reachable() -> Result<()> {
    cannot_run(
        |root| {
            with_release_configuration(root)?;
            git(root, &["init", "--quiet"])?;
            commit(root, SDK_FILE, "feat: a feature of the SDK")
        },
        "no tag `sdk-typescript-v*` is reachable",
    )
}

#[test]
fn cannot_run_when_the_tag_of_the_manifest_s_version_is_not_reachable() -> Result<()> {
    cannot_run(
        |root| {
            with_release_configuration(root)?;
            git(root, &["init", "--quiet"])?;
            commit(root, "README.md", "docs: a page")?;
            git(root, &["checkout", "--quiet", "-b", "elsewhere"])?;
            commit(root, SDK_FILE, "chore: release main")?;
            git(root, &["tag", RELEASED])?;
            git(root, &["checkout", "--quiet", "-"])
        },
        "is not reachable from HEAD",
    )
}

#[test]
fn cannot_run_outside_a_git_repository() -> Result<()> {
    cannot_run(with_release_configuration, "not a git repository")
}

fn fails_after_commits(commits: &[(&str, &str)], mentions: &'static str) -> Result<()> {
    assert_fails_after(
        CHECK,
        NEXT_RELEASE,
        &Expected {
            rule: CHECK,
            path: Some(EXAMPLE),
            line: None,
            mentions: Some(mentions),
        },
        |root| {
            released(root)?;
            for (path, message) in commits {
                commit(root, path, message)?;
            }
            Ok(())
        },
    )
}

/// The check judges nothing: it exits 2 and says why, as with a registry it cannot reach.
fn cannot_run(prepare: impl FnOnce(&Path) -> Result<()>, mentions: &str) -> Result<()> {
    const EXIT_CANNOT_RUN: i32 = 2;
    let run = common::run_after(CHECK, NEXT_RELEASE, prepare)?;
    ensure!(
        run.exit_code == Some(EXIT_CANNOT_RUN) && run.stderr.contains(mentions),
        "`checks {CHECK}` must exit {EXIT_CANNOT_RUN} mentioning {mentions:?}\n{run}"
    );
    Ok(())
}

/// The repository's own release configuration, so the tests prove its rules.
fn with_release_configuration(root: &Path) -> Result<()> {
    const CONFIG: &str = "release-please-config.json";
    fs::copy(common::repository_root().join(CONFIG), root.join(CONFIG))
        .with_context(|| format!("adding the repository's {CONFIG}"))?;
    Ok(())
}

/// The fixture as the SDK's 0.1.0 release left it: one commit, tagged as release-please tags it.
fn released(root: &Path) -> Result<()> {
    with_release_configuration(root)?;
    git(root, &["init", "--quiet"])?;
    git(root, &["add", "--all"])?;
    git(
        root,
        &["commit", "--quiet", "--message", "chore: release main"],
    )?;
    git(root, &["tag", RELEASED])
}

/// A commit with `message` that changes `path` and whatever the test wrote before it.
fn commit(root: &Path, path: &str, message: &str) -> Result<()> {
    let file = root.join(path);
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let before = fs::read_to_string(&file).unwrap_or_default();
    fs::write(&file, format!("{before}{message}\n"))?;
    git(root, &["add", "--all"])?;
    git(root, &["commit", "--quiet", "--message", message])
}

fn git(root: &Path, args: &[&str]) -> Result<()> {
    git_output(root, args).map(drop)
}

/// git isolated from the developer's own configuration, such as commit signing or hooks, and
/// from any repository that started the tests.
fn git_output(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "checks")
        .env("GIT_AUTHOR_EMAIL", "checks@example.invalid")
        .env("GIT_COMMITTER_NAME", "checks")
        .env("GIT_COMMITTER_EMAIL", "checks@example.invalid")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .with_context(|| format!("starting git {args:?}"))?;
    ensure!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
