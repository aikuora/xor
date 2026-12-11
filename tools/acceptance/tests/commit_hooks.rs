//! With the git hooks installed in a clone, a commit is refused for a message that breaks the
//! commit convention, for a staged secret and for a failing check, and a valid commit enters with
//! its Rust files formatted.

mod common;

use std::fs;
use std::hash::{BuildHasher, Hasher, RandomState};

use anyhow::{Context, Result, ensure};
use common::{Outcome, RepositoryClone, command, run, run_success};

const IDENTITY: [(&str, &str); 3] = [
    ("user.name", "Acceptance Test"),
    ("user.email", "acceptance@example.invalid"),
    ("commit.gpgsign", "false"),
];

const VALID_MESSAGE: &str = "test: add a file the hooks judge";

const BROKEN_MESSAGES: [&str; 5] = [
    "Update the readme",
    "feature: update the readme",
    "docs(readme): update the readme",
    "docs: update the readme so that its subject runs past the seventy-two character limit",
    "docs: update the readme\n\nThis body line runs past the seventy-two character limit that the convention sets.",
];

const README: &str = "README.md";
const README_ADDITION: &str = "\nA line the commit-message hook judges.\n";

const ACCESS_NOTE: &str = "docs/access.txt";
const HARMLESS_NOTE: &str = "The token is read from the environment.\n";
const TOKEN_PREFIX: &str = "ghp_";
const TOKEN_BODY_LENGTH: u64 = 36;
const TOKEN_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

const PLANTED_TEST: &str = "tools/acceptance/tests/planted_check.rs";
const TEST_WITH_DEBUG_MACRO: &str = "#[test]
fn doubles() {
    let doubled = dbg!(2 * 2);
    assert_eq!(doubled, 4);
}
";
const TEST_WITHOUT_DEBUG_MACRO: &str = "#[test]
fn doubles() {
    let doubled = 2 * 2;
    assert_eq!(doubled, 4);
}
";

const FORMATTED_TEST: &str = "tools/acceptance/tests/formatted_by_hook.rs";
const UNFORMATTED_SOURCE: &str = "#[test]   fn   sums(){assert_eq!(1+1,2);}\n";
const FORMATTED_SOURCE: &str = "#[test]
fn sums() {
    assert_eq!(1 + 1, 2);
}
";

#[test]
fn refuses_a_commit_whose_message_breaks_the_convention() -> Result<()> {
    let clone = hooked_clone("message")?;
    let readme = fs::read_to_string(clone.path().join(README))?;
    write_and_stage(&clone, README, &format!("{readme}{README_ADDITION}"))?;
    let before = head(&clone)?;
    for message in BROKEN_MESSAGES {
        let attempt = commit(&clone, message)?;
        ensure!(
            !attempt.succeeded() && head(&clone)? == before,
            "the message {message:?} must be refused\n{attempt}"
        );
    }
    // The same change enters with a valid message, so each refusal came from its message alone.
    assert_enters(&clone, &before)
}

#[test]
fn refuses_a_commit_with_a_staged_secret() -> Result<()> {
    let clone = hooked_clone("secret")?;
    let token = fake_github_token()?;
    write_and_stage(&clone, ACCESS_NOTE, &format!("GITHUB_TOKEN={token}\n"))?;
    let before = head(&clone)?;
    let attempt = commit(&clone, VALID_MESSAGE)?;
    ensure!(
        !attempt.succeeded() && head(&clone)? == before,
        "a staged secret must be refused\n{attempt}"
    );
    // Without the token the same file enters, so the refusal came from the secret.
    write_and_stage(&clone, ACCESS_NOTE, HARMLESS_NOTE)?;
    assert_enters(&clone, &before)
}

#[test]
fn refuses_a_commit_that_fails_a_check() -> Result<()> {
    let clone = hooked_clone("check")?;
    write_and_stage(&clone, PLANTED_TEST, TEST_WITH_DEBUG_MACRO)?;
    let before = head(&clone)?;
    let attempt = commit(&clone, VALID_MESSAGE)?;
    ensure!(
        !attempt.succeeded() && head(&clone)? == before,
        "a change that fails the lints must be refused\n{attempt}"
    );
    // Without the debugging macro the same test enters, so the refusal came from the lint.
    write_and_stage(&clone, PLANTED_TEST, TEST_WITHOUT_DEBUG_MACRO)?;
    assert_enters(&clone, &before)
}

#[test]
fn a_valid_commit_enters_with_its_rust_files_formatted() -> Result<()> {
    let clone = hooked_clone("formatted")?;
    write_and_stage(&clone, FORMATTED_TEST, UNFORMATTED_SOURCE)?;
    let before = head(&clone)?;
    assert_enters(&clone, &before)?;
    let committed = git(&clone, &["show", &format!("HEAD:{FORMATTED_TEST}")])?;
    ensure!(
        committed.stdout == FORMATTED_SOURCE,
        "the committed file must be formatted, found:\n{}",
        committed.stdout
    );
    let status = git(&clone, &["status", "--porcelain"])?;
    ensure!(
        status.stdout.trim().is_empty(),
        "the formatted file must be staged again, leaving nothing behind:\n{}",
        status.stdout
    );
    Ok(())
}

fn hooked_clone(label: &str) -> Result<RepositoryClone> {
    let clone = RepositoryClone::create(&format!("hooks-{label}"))?;
    for (key, value) in IDENTITY {
        git(&clone, &["config", key, value])?;
    }
    run_success(command("lefthook", clone.path()).arg("install"))?;
    Ok(clone)
}

fn git(clone: &RepositoryClone, arguments: &[&str]) -> Result<Outcome> {
    run_success(command("git", clone.path()).args(arguments))
}

fn head(clone: &RepositoryClone) -> Result<String> {
    Ok(git(clone, &["rev-parse", "HEAD"])?.stdout.trim().to_owned())
}

fn commit(clone: &RepositoryClone, message: &str) -> Result<Outcome> {
    run(command("git", clone.path()).args(["commit", "--message", message]))
}

fn assert_enters(clone: &RepositoryClone, before: &str) -> Result<()> {
    let attempt = commit(clone, VALID_MESSAGE)?;
    ensure!(
        attempt.succeeded() && head(clone)? != before,
        "a valid commit must enter\n{attempt}"
    );
    Ok(())
}

fn write_and_stage(clone: &RepositoryClone, path: &str, contents: &str) -> Result<()> {
    let file = clone.path().join(path);
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(&file, contents).with_context(|| format!("writing {path}"))?;
    git(clone, &["add", "--", path])?;
    Ok(())
}

// Built at run time, so the repository's own secret scan never finds a token in this file.
fn fake_github_token() -> Result<String> {
    let state = RandomState::new();
    let alphabet_length = u64::try_from(TOKEN_ALPHABET.len())?;
    let mut token = String::from(TOKEN_PREFIX);
    for position in 0..TOKEN_BODY_LENGTH {
        let mut hasher = state.build_hasher();
        hasher.write_u64(position);
        let index = usize::try_from(hasher.finish() % alphabet_length)?;
        token.push(char::from(TOKEN_ALPHABET[index]));
    }
    Ok(token)
}
