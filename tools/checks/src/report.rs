//! Turns the reports of external tools into violations.

use std::path::Path;
use std::process::Output;

use crate::error::CheckError;
use crate::tools;
use crate::violation::Violation;

/// The violations a tool found, or why it failed: a tool that fails without reporting any
/// violation could not judge the repository, and that is never a pass.
pub fn judged(
    tool: &str,
    output: &Output,
    violations: Vec<Violation>,
) -> Result<Vec<Violation>, CheckError> {
    if output.status.success() || !violations.is_empty() {
        Ok(violations)
    } else {
        Err(CheckError::Tool {
            tool: tool.to_owned(),
            detail: tools::failure_detail(output),
        })
    }
}

/// Lines such as `path:line: warning: message` or `path:line:column: warning: message`, the
/// format of compilers that editors understand. Absolute paths become relative to `root`.
pub fn warnings(report: &str, rule: &str, root: &Path) -> Vec<Violation> {
    let prefix = root
        .canonicalize()
        .map_or_default(|path| format!("{}/", path.display()));
    report
        .lines()
        .filter_map(|line| {
            let (location, message) = line.split_once(": warning: ")?;
            let (path, line_number) = path_and_line(location)?;
            let path = path.strip_prefix(prefix.as_str()).unwrap_or(path);
            Some(Violation::new(path, line_number, rule, message.trim()))
        })
        .collect()
}

fn path_and_line(location: &str) -> Option<(&str, usize)> {
    let (rest, last) = location.rsplit_once(':')?;
    let last: usize = last.parse().ok()?;
    match rest.rsplit_once(':') {
        Some((path, line)) if line.parse::<usize>().is_ok() => Some((path, line.parse().ok()?)),
        _ => Some((rest, last)),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::warnings;

    #[test]
    fn an_empty_report_has_no_violation() {
        assert_eq!(
            warnings("", "rule", Path::new(".")),
            [] as [crate::violation::Violation; 0]
        );
    }

    #[test]
    fn a_warning_with_a_line_becomes_a_violation() {
        let violations = warnings(
            "src/lib.rs:12: warning: decide has 11 CCN\n",
            "complexity",
            Path::new("."),
        );
        assert_eq!(
            (violations[0].path.as_str(), violations[0].line),
            ("src/lib.rs", 12)
        );
    }

    #[test]
    fn a_column_after_the_line_is_ignored() {
        let violations = warnings(
            "src/lib.rs:1:12: warning: Found 14 lines\nFound 1 clones.\n",
            "duplication",
            Path::new("."),
        );
        assert_eq!(violations.len(), 1);
        assert_eq!(
            (violations[0].path.as_str(), violations[0].line),
            ("src/lib.rs", 1)
        );
    }

    #[test]
    fn lines_that_are_not_warnings_are_skipped() {
        assert_eq!(
            warnings(
                "Found 0 clones.\nsrc/lib.rs:x: warning: y\n",
                "rule",
                Path::new(".")
            )
            .len(),
            0
        );
    }
}
