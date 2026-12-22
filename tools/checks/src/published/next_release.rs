//! The SDK's next release, worked out as release-please will make it: the version in
//! `.release-please-manifest.json`, the commits since its tag that touch the SDK's folder, and the
//! rules of `release-please-config.json`. git answers, and a history it cannot answer from judges
//! nothing: the check fails rather than pass without knowing.

use std::fs;
use std::io;
use std::path::Path;
use std::process::Output;

use serde_json::Value;

use super::SDK;
use super::release::{self, Rules};
use super::version::Version;
use crate::error::CheckError;
use crate::tools;

const CONFIG: &str = "release-please-config.json";
const MANIFEST: &str = ".release-please-manifest.json";
const GIT: &str = "git";
/// git's exit status when `merge-base --is-ancestor` answers no.
const NOT_ANCESTOR: i32 = 1;

/// `None` when no commit since the last release makes another, or when this repository does not
/// release the SDK with release-please.
pub fn next_release(root: &Path) -> Result<Option<Version>, CheckError> {
    let Some(config) = read_json(&root.join(CONFIG))? else {
        return Ok(None);
    };
    let Some((folder, package)) = sdk_package(&config) else {
        return Ok(None);
    };
    let current = released(root, folder)?;
    let component = package["component"]
        .as_str()
        .ok_or_else(|| invalid(CONFIG, format!("names no `component` for `{folder}`")))?;
    ensure_whole_history(root)?;
    let tag = format!("{component}-v{current}");
    if is_being_released(root, &tag, component)? {
        return Ok(Some(current));
    }
    let messages = messages_since(root, &tag, folder)?;
    Ok(release::next_version(
        current,
        &messages,
        &Rules::read(&config, package),
    ))
}

/// Whether the manifest's version is itself the release being made. Only release-please's own
/// pull request raises that version before its tag exists; and a tag on the commit judged is the
/// release being published, as in the run that tag starts.
fn is_being_released(root: &Path, tag: &str, component: &str) -> Result<bool, CheckError> {
    let Some(tagged) = tagged_commit(root, tag)? else {
        ensure_some_tag(root, component)?;
        return Ok(true);
    };
    ensure_ancestor(root, tag)?;
    Ok(tagged == git_line(root, &["rev-parse", "--verify", "HEAD^{commit}"])?)
}

/// The messages of the commits after `tag` up to HEAD that change a file under `folder`.
/// release-please gives a package every commit that changes a file under its folder, on any
/// branch merged in. Merge commits are left out: `main` is squashed, and a pull request's checkout
/// adds only GitHub's merge, whose message is no conventional commit.
fn messages_since(root: &Path, tag: &str, folder: &str) -> Result<Vec<String>, CheckError> {
    let range = format!("{tag}..HEAD");
    let path = format!("{folder}/");
    let args = [
        "log",
        "-z",
        "--full-history",
        "--no-merges",
        "--format=%B",
        range.as_str(),
        "--",
        path.as_str(),
    ];
    let output = git(root, &args)?;
    Ok(String::from_utf8_lossy(&output.stdout)
        .split('\0')
        .map(str::trim)
        .filter(|message| !message.is_empty())
        .map(str::to_owned)
        .collect())
}

/// The package release-please releases as the SDK, and its folder.
fn sdk_package(config: &Value) -> Option<(&str, &Value)> {
    config["packages"]
        .as_object()?
        .iter()
        .find(|(_, package)| package["package-name"].as_str() == Some(SDK))
        .map(|(folder, package)| (folder.as_str(), package))
}

/// The version the manifest holds for the SDK's folder: its last release.
fn released(root: &Path, folder: &str) -> Result<Version, CheckError> {
    let manifest = read_json(&root.join(MANIFEST))?
        .ok_or_else(|| invalid(MANIFEST, format!("is missing, and {CONFIG} releases {SDK}")))?;
    manifest[folder]
        .as_str()
        .and_then(Version::parse)
        .ok_or_else(|| {
            invalid(
                MANIFEST,
                format!("holds no MAJOR.MINOR.PATCH for `{folder}`"),
            )
        })
}

fn ensure_whole_history(root: &Path) -> Result<(), CheckError> {
    if git_line(root, &["rev-parse", "--is-shallow-repository"])? == "true" {
        return Err(CheckError::NextRelease(
            "the clone is shallow; fetch the whole history and its tags".to_owned(),
        ));
    }
    Ok(())
}

/// The commit a tag points to, or `None` when there is no such tag.
fn tagged_commit(root: &Path, tag: &str) -> Result<Option<String>, CheckError> {
    let reference = format!("refs/tags/{tag}^{{commit}}");
    let output = tools::run(
        Path::new(GIT),
        ["rev-parse", "--verify", "--quiet", reference.as_str()],
        root,
    )?;
    Ok(output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned()))
}

/// With no tag of the manifest's version, a tag of an earlier release must be reachable: without
/// one, the tags were not fetched, rather than a release being prepared.
fn ensure_some_tag(root: &Path, component: &str) -> Result<(), CheckError> {
    let pattern = format!("{component}-v*");
    let tags = git_line(root, &["tag", "--merged", "HEAD", "--list", &pattern])?;
    if tags.is_empty() {
        return Err(CheckError::NextRelease(format!(
            "no tag `{pattern}` is reachable from HEAD; fetch the tags"
        )));
    }
    Ok(())
}

fn ensure_ancestor(root: &Path, tag: &str) -> Result<(), CheckError> {
    let output = tools::run(
        Path::new(GIT),
        ["merge-base", "--is-ancestor", tag, "HEAD"],
        root,
    )?;
    match output.status.code() {
        Some(0) => Ok(()),
        Some(NOT_ANCESTOR) => Err(CheckError::NextRelease(format!(
            "the tag `{tag}` of the manifest's version is not reachable from HEAD"
        ))),
        _ => Err(git_failure(&output)),
    }
}

fn git(root: &Path, args: &[&str]) -> Result<Output, CheckError> {
    let output = tools::run(Path::new(GIT), args, root)?;
    if output.status.success() {
        Ok(output)
    } else {
        Err(git_failure(&output))
    }
}

/// What a git command that succeeded printed, without its surrounding whitespace.
fn git_line(root: &Path, args: &[&str]) -> Result<String, CheckError> {
    let output = git(root, args)?;
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn git_failure(output: &Output) -> CheckError {
    CheckError::Tool {
        tool: GIT.to_owned(),
        detail: tools::failure_detail(output),
    }
}

/// A JSON file, or `None` when it does not exist.
fn read_json(path: &Path) -> Result<Option<Value>, CheckError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(CheckError::file(path, error)),
    };
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|error| CheckError::InvalidConfig {
            path: path.display().to_string(),
            detail: error.to_string(),
        })
}

fn invalid(file: &str, detail: String) -> CheckError {
    CheckError::InvalidConfig {
        path: file.to_owned(),
        detail,
    }
}
