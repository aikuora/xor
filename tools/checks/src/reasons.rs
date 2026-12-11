//! Every suppression of a check carries its reason on the same line, or in the same attribute.

use std::path::Path;

use crate::error::CheckError;
use crate::sources;
use crate::violation::Violation;

mod deny_entries;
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

/// Comments that silence a devtool; each needs ` -- <reason>` after it.
const COMMENT_MARKERS: [&str; 4] = [
    concat!("jscpd", ":ignore-start"),
    concat!("#lizard", " forgives"),
    concat!("betterleaks", ":allow"),
    concat!("gitleaks", ":allow"),
];

/// Where the fixtures of the checks' own tests plant suppressions without reasons on purpose.
const FIXTURES: &str = "tests/fixtures/";

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let mut violations = Vec::new();
    for file in sources::files(root)? {
        if file.relative.contains(FIXTURES) {
            continue;
        }
        if file.file_name() == "deny.toml" {
            violations.extend(deny_entries::judge(&file.relative, &file.read()?));
        } else if file.is_code() {
            violations.extend(judge(&file.relative, &file.read()?));
        }
    }
    Ok(violations)
}

pub fn judge(path: &str, text: &str) -> Vec<Violation> {
    let mut violations = judge_attributes(path, text);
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

fn judge_attributes(path: &str, text: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    for attribute in LINT_ATTRIBUTES {
        for (at, _) in text.match_indices(attribute) {
            let body = attribute_body(&text[at..]);
            if !has_attribute_reason(body) {
                let line = text[..at].matches('\n').count() + 1;
                violations.push(Violation::new(
                    path,
                    line,
                    RULE,
                    "a lint attribute without `reason = \"...\"`",
                ));
            }
        }
    }
    violations.sort_by_key(|violation| violation.line);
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
