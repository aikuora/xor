//! The workspace passes Clippy with the repository's lints and `clippy.toml`, warnings as errors.

use std::path::Path;

use serde_json::Value;

use crate::error::CheckError;
use crate::violation::Violation;
use crate::{report, tools};

pub const RULE: &str = "clippy";

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let args = [
        "clippy",
        "--workspace",
        "--all-targets",
        "--message-format=json",
        "--",
        "-D",
        "warnings",
    ];
    let output = tools::run(Path::new("cargo"), args, root)?;
    let violations = parse(&String::from_utf8_lossy(&output.stdout));
    report::judged("cargo clippy", &output, violations)
}

/// Each error cargo reports as a `compiler-message`, at its primary span, once even when two
/// targets of a crate report it. The rule is the lint, such as `clippy::too_many_lines`, so a
/// failure says which limit broke.
pub fn parse(messages: &str) -> Vec<Violation> {
    let mut violations: Vec<Violation> = messages
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|value| value["reason"] == "compiler-message")
        .filter_map(|value| violation(&value["message"]))
        .collect();
    violations.sort_by(|left, right| {
        (&left.path, left.line, &left.rule).cmp(&(&right.path, right.line, &right.rule))
    });
    violations.dedup();
    violations
}

fn violation(message: &Value) -> Option<Violation> {
    if message["level"] != "error" {
        return None;
    }
    let lint = message["code"]["code"].as_str().unwrap_or(RULE);
    let span = message["spans"]
        .as_array()?
        .iter()
        .find(|span| span["is_primary"] == true)?;
    let path = span["file_name"].as_str()?;
    let line_number = usize::try_from(span["line_start"].as_u64()?).ok()?;
    let text = message["message"].as_str().unwrap_or_default();
    Some(Violation::new(path, line_number, lint, text))
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn no_message_means_no_violation() {
        assert_eq!(parse(""), [] as [crate::violation::Violation; 0]);
    }

    #[test]
    fn an_error_with_a_lint_becomes_a_violation() {
        let message = r#"{"reason":"compiler-message","message":{"level":"error","message":"this function has too many lines (61/60)","code":{"code":"clippy::too_many_lines"},"spans":[{"is_primary":true,"file_name":"src/lib.rs","line_start":3}]}}"#;
        let violations = parse(message);
        assert_eq!(violations.len(), 1);
        assert_eq!(violations[0].rule, "clippy::too_many_lines");
    }

    #[test]
    fn a_summary_without_a_span_is_not_a_violation() {
        let message = r#"{"reason":"compiler-message","message":{"level":"error","message":"could not compile","code":null,"spans":[]}}"#;
        assert_eq!(parse(message), [] as [crate::violation::Violation; 0]);
    }
}
