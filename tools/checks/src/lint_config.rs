//! Lints are configured once, at the root: no crate may loosen them.

use std::path::Path;

use crate::error::CheckError;
use crate::sources;
use crate::violation::Violation;

#[cfg(test)]
mod tests;

pub const RULE: &str = "lint-config";

/// Files that configure Rust's formatter or linter. Cargo's own configuration, `.cargo/config*`,
/// can also pass flags that silence lints.
const CONFIG_FILES: [&str; 4] = [
    "clippy.toml",
    ".clippy.toml",
    "rustfmt.toml",
    ".rustfmt.toml",
];

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let mut violations = Vec::new();
    for file in sources::files(root)? {
        if file.is_test() {
            continue;
        }
        if is_config_below_root(&file.relative) {
            violations.push(Violation::new(
                &file.relative,
                0,
                RULE,
                "lint configuration below the root",
            ));
        } else if file.file_name() == "Cargo.toml" && file.relative != "Cargo.toml" {
            violations.extend(judge_member(&file.relative, &file.read()?));
        }
    }
    Ok(violations)
}

fn is_config_below_root(relative: &str) -> bool {
    let Some((folder, name)) = relative.rsplit_once('/') else {
        return false;
    };
    if name.starts_with("config") {
        return folder == ".cargo" || folder.ends_with("/.cargo");
    }
    CONFIG_FILES.contains(&name)
}

/// A member inherits the workspace's lints with `[lints] workspace = true` and nothing else.
pub fn judge_member(path: &str, text: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    let mut in_lints = false;
    let mut inherits = false;
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('[') {
            in_lints = line == "[lints]";
            if line.starts_with("[lints.") {
                violations.push(Violation::new(
                    path,
                    index + 1,
                    RULE,
                    format!("`{line}` loosens or changes the workspace's lints"),
                ));
            }
        } else if in_lints && !line.is_empty() && !line.starts_with('#') {
            if is_workspace_true(line) {
                inherits = true;
            } else {
                violations.push(Violation::new(
                    path,
                    index + 1,
                    RULE,
                    format!("`{line}` in [lints]"),
                ));
            }
        }
    }
    if !inherits {
        violations.push(Violation::new(
            path,
            0,
            RULE,
            "missing `[lints] workspace = true`",
        ));
    }
    violations
}

fn is_workspace_true(line: &str) -> bool {
    line.split('#')
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .collect::<String>()
        == "workspace=true"
}
