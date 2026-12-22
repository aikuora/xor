//! Every example has a version of its own and names a range of `@aikuora/xor` that a published
//! version or the SDK's next release satisfies, so a builder's copy installs once that release is
//! published. The registry answers through pnpm, so the check needs the network; git answers for
//! the next release.

mod next_release;
mod release;
mod version;

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::error::CheckError;
use crate::tools;
use crate::violation::Violation;
use version::Version;

pub const RULE: &str = "published";

const EXAMPLES: &str = "examples";
/// An example's project is `examples/<name>/xor/`, the folder a builder gets from it.
const PROJECT: &str = "xor";
const MANIFEST: &str = "package.json";
const SDK: &str = "@aikuora/xor";
const PNPM: &str = "pnpm";

/// pnpm's error codes when no published version satisfies a range: none matches it, the package
/// was never published, or the range names no registry version (such as `workspace:*`).
const UNSATISFIED: [&str; 3] = [
    "ERR_PNPM_PACKAGE_NOT_FOUND",
    "ERR_PNPM_FETCH_404",
    "ERR_PNPM_INVALID_PACKAGE_NAME",
];

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let next = next_release::next_release(root)?;
    let mut violations = Vec::new();
    for manifest in manifests(root)? {
        violations.extend(judge(root, &manifest, next)?);
    }
    Ok(violations)
}

/// Every `examples/<name>/xor/package.json`, by name.
fn manifests(root: &Path) -> Result<Vec<PathBuf>, CheckError> {
    let examples = root.join(EXAMPLES);
    if !examples.is_dir() {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for entry in fs::read_dir(&examples).map_err(|error| CheckError::file(&examples, error))? {
        let entry = entry.map_err(|error| CheckError::file(&examples, error))?;
        let manifest = entry.path().join(PROJECT).join(MANIFEST);
        if manifest.is_file() {
            found.push(manifest);
        }
    }
    found.sort();
    Ok(found)
}

fn judge(
    root: &Path,
    manifest: &Path,
    next: Option<Version>,
) -> Result<Vec<Violation>, CheckError> {
    let text = fs::read_to_string(manifest).map_err(|error| CheckError::file(manifest, error))?;
    let package: Value =
        serde_json::from_str(&text).map_err(|error| CheckError::InvalidConfig {
            path: manifest.display().to_string(),
            detail: error.to_string(),
        })?;
    let path = manifest
        .strip_prefix(root)
        .unwrap_or(manifest)
        .display()
        .to_string();
    let mut violations = Vec::new();
    if !package["version"].as_str().is_some_and(is_version) {
        violations.push(Violation::new(
            &path,
            0,
            RULE,
            "has no version of its own: `version` must be MAJOR.MINOR.PATCH",
        ));
    }
    match package["dependencies"][SDK].as_str() {
        None => violations.push(Violation::new(
            &path,
            0,
            RULE,
            format!("names no range of {SDK} in `dependencies`"),
        )),
        Some(range) if !installs(range, next)? => {
            violations.push(Violation::new(&path, 0, RULE, unsatisfied(range, next)));
        }
        Some(_) => {}
    }
    Ok(violations)
}

/// `MAJOR.MINOR.PATCH`, with any pre-release or build after it, as npm requires a version.
fn is_version(text: &str) -> bool {
    let core = text.split(['-', '+']).next().unwrap_or_default();
    Version::parse(core).is_some()
}

/// The SDK's next release is judged first, with no network; a range in a form this check does
/// not read is left to the registry, which also judges a range the next release misses.
fn installs(range: &str, next: Option<Version>) -> Result<bool, CheckError> {
    if next.and_then(|next| version::satisfies(range, next)) == Some(true) {
        return Ok(true);
    }
    is_published(range)
}

fn unsatisfied(range: &str, next: Option<Version>) -> String {
    let next = next.map_or_else(
        || "and no release of it is coming".to_owned(),
        |next| format!("nor does its next release, {next}"),
    );
    format!("no published version of {SDK} satisfies `{range}`, {next}")
}

fn is_published(range: &str) -> Result<bool, CheckError> {
    let spec = format!("{SDK}@{range}");
    let output = tools::run_on_path(PNPM, ["view", spec.as_str(), "version", "--json"])?;
    satisfied(
        output.status.success(),
        &String::from_utf8_lossy(&output.stdout),
    )
    .ok_or_else(|| CheckError::Tool {
        tool: PNPM.to_owned(),
        detail: tools::failure_detail(&output),
    })
}

/// pnpm's answer to `view <package>@<range> version --json`: the version, or a list of them, that
/// satisfy the range; or an error whose code says none does. Any other answer, such as a registry
/// that cannot be reached, judges nothing.
fn satisfied(success: bool, answer: &str) -> Option<bool> {
    match serde_json::from_str::<Value>(answer).ok()? {
        Value::String(version) if success => Some(!version.is_empty()),
        Value::Array(versions) if success => Some(!versions.is_empty()),
        error @ Value::Object(_) if !success => {
            let code = error["error"]["code"].as_str()?;
            UNSATISFIED.contains(&code).then_some(false)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{is_version, satisfied};

    #[test]
    fn a_published_version_satisfies_the_range() {
        assert_eq!(satisfied(true, "\"0.1.0\"\n"), Some(true));
    }

    #[test]
    fn several_published_versions_satisfy_the_range() {
        assert_eq!(satisfied(true, "[\"0.1.0\", \"0.1.1\"]"), Some(true));
    }

    #[test]
    fn an_empty_list_satisfies_nothing() {
        assert_eq!(satisfied(true, "[]"), Some(false));
    }

    #[test]
    fn no_matching_version_is_unsatisfied() {
        let answer = r#"{"error":{"code":"ERR_PNPM_PACKAGE_NOT_FOUND","message":"No matching version found for @aikuora/xor@^9.0.0"}}"#;
        assert_eq!(satisfied(false, answer), Some(false));
    }

    #[test]
    fn a_range_that_is_no_registry_version_is_unsatisfied() {
        let answer = r#"{"error":{"code":"ERR_PNPM_INVALID_PACKAGE_NAME","message":"This command only supports registry packages."}}"#;
        assert_eq!(satisfied(false, answer), Some(false));
    }

    #[test]
    fn an_unreachable_registry_judges_nothing() {
        let answer = r#"{"error":{"code":"ERR_PNPM_RESOLVING_NPM_RESOLVER_NETWORK_ERROR","message":"Connection refused"}}"#;
        assert_eq!(satisfied(false, answer), None);
    }

    #[test]
    fn an_answer_that_is_not_json_judges_nothing() {
        assert_eq!(satisfied(false, "error: unexpected argument"), None);
        assert_eq!(satisfied(true, ""), None);
    }

    #[test]
    fn a_version_has_three_numbers() {
        assert!(is_version("0.1.0"));
        assert!(is_version("1.2.3-rc.1+build.5"));
        assert!(!is_version(""));
        assert!(!is_version("1.2"));
        assert!(!is_version("1.x.0"));
        assert!(!is_version("v1.2.3"));
    }
}
