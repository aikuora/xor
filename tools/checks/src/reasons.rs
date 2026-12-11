//! Every suppression of a check carries its reason on the same line, or in the same attribute.

use std::path::Path;

use crate::error::CheckError;
use crate::sources::{self, RepoFile};
use crate::violation::Violation;

mod deny_entries;
mod exceptions;
mod osv_ignores;
#[cfg(test)]
mod tests;

pub const RULE: &str = "reasons";

/// The Rust attributes that silence a lint; each needs `reason = "..."`. Split so this file does
/// not contain what it searches for.
const LINT_ATTRIBUTES: [&str; 4] = [
    concat!("#[", "allow("),
    concat!("#![", "allow("),
    concat!("#[", "expect("),
    concat!("#![", "expect("),
];

/// Attributes that can carry a lint attribute under a condition, as `cfg_attr(..., expect(...))`.
const CONDITIONAL_ATTRIBUTES: [&str; 2] = [concat!("#[", "cfg_attr("), concat!("#![", "cfg_attr(")];

/// Comments that silence a devtool; each needs ` -- <reason>` after it.
const COMMENT_MARKERS: [&str; 4] = [
    concat!("jscpd", ":ignore-start"),
    concat!("#lizard", " forgives"),
    concat!("betterleaks", ":allow"),
    concat!("gitleaks", ":allow"),
];

/// Where the fixtures of the checks' own tests plant suppressions without reasons on purpose.
const FIXTURES: &str = "tools/checks/tests/fixtures/";
/// Configuration files, where a devtool's suppression comment can live as well as in code.
const CONFIGURATION: [&str; 5] = ["yml", "yaml", "toml", "json", "example"];

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let files = sources::files(root)?;
    let crates = crate_folders(&files);
    let mut violations = Vec::new();
    for file in files
        .iter()
        .filter(|file| !file.relative.starts_with(FIXTURES))
    {
        violations.extend(judge_file(file, crate_of(&crates, &file.relative))?);
    }
    Ok(violations)
}

/// The folder of every crate below the root: where a `Cargo.toml` is.
fn crate_folders(files: &[RepoFile]) -> Vec<&str> {
    files
        .iter()
        .filter_map(|file| file.relative.strip_suffix("/Cargo.toml"))
        .collect()
}

/// The innermost crate folder that holds `path`.
fn crate_of<'a>(crates: &[&'a str], path: &str) -> Option<&'a str> {
    crates
        .iter()
        .filter(|folder| {
            path.strip_prefix(**folder)
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .max_by_key(|folder| folder.len())
        .copied()
}

/// Each kind of file has its own suppressions: cargo-deny's and osv-scanner's entries, lint
/// attributes and comments in code, and comments in configuration.
fn judge_file(file: &RepoFile, crate_folder: Option<&str>) -> Result<Vec<Violation>, CheckError> {
    let path = file.relative.as_str();
    if file.is_code() {
        return Ok(judge_in_crate(path, crate_folder, &file.read()?));
    }
    let judge_text: fn(&str, &str) -> Vec<Violation> = match file.file_name() {
        "deny.toml" => deny_entries::judge,
        "osv-scanner.toml" => osv_ignores::judge,
        _ if is_configuration(path) => judge_markers,
        _ => return Ok(Vec::new()),
    };
    Ok(judge_text(path, &file.read()?))
}

fn judge_in_crate(path: &str, crate_folder: Option<&str>, text: &str) -> Vec<Violation> {
    let mut violations = judge_attributes(path, crate_folder, text);
    violations.extend(judge_markers(path, text));
    violations
}

fn is_configuration(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, extension)| CONFIGURATION.contains(&extension))
}

/// The devtools' suppression comments of any file.
fn judge_markers(path: &str, text: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    for (index, line) in text.lines().enumerate() {
        for marker in COMMENT_MARKERS {
            if line
                .find(marker)
                .is_some_and(|at| !has_comment_reason(&line[at + marker.len()..]))
            {
                violations.push(Violation::new(
                    path,
                    index + 1,
                    RULE,
                    format!("`{marker}` without ` -- <reason>`"),
                ));
            }
        }
    }
    violations
}

fn judge_attributes(path: &str, crate_folder: Option<&str>, text: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    for attribute in LINT_ATTRIBUTES.iter().chain(&CONDITIONAL_ATTRIBUTES) {
        for (at, _) in text.match_indices(attribute) {
            let body = attribute_body(&text[at..]);
            let line = text[..at].matches('\n').count() + 1;
            violations.extend(judge_attribute(path, crate_folder, line, body));
        }
    }
    violations.sort_by_key(|violation| violation.line);
    violations
}

/// A lint attribute needs a reason, and a guarded lint its crate. A conditional attribute is
/// judged only when it carries a lint attribute.
fn judge_attribute(
    path: &str,
    crate_folder: Option<&str>,
    line: usize,
    body: &str,
) -> Vec<Violation> {
    let silences = body.contains("allow(") || body.contains("expect(");
    if !silences {
        return Vec::new();
    }
    let mut violations = exceptions::judge(path, crate_folder, line, body);
    if !has_attribute_reason(body) {
        violations.push(Violation::new(
            path,
            line,
            RULE,
            "a lint attribute without `reason = \"...\"`",
        ));
    }
    violations
}

/// The attribute from its `#` to its closing bracket, which rustfmt may put on another line.
fn attribute_body(text: &str) -> &str {
    let mut depth = 0_usize;
    let mut in_string = false;
    let mut previous = ' ';
    for (at, character) in text.char_indices() {
        match character {
            '"' if previous != '\\' => in_string = !in_string,
            '[' if !in_string => depth += 1,
            ']' if !in_string => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return &text[..=at];
                }
            }
            _ => {}
        }
        previous = character;
    }
    text
}

fn has_attribute_reason(body: &str) -> bool {
    body.match_indices("reason").any(|(at, _)| {
        let rest = body[at + "reason".len()..].trim_start();
        rest.strip_prefix('=')
            .map(str::trim_start)
            .and_then(|value| value.strip_prefix('"'))
            .is_some_and(|value| value.chars().next().is_some_and(|first| first != '"'))
    })
}

fn has_comment_reason(after_marker: &str) -> bool {
    after_marker
        .split_once(" -- ")
        .is_some_and(|(_, reason)| !reason.trim().is_empty())
}
