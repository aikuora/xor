//! osv-scanner's own suppressions: every ignored advisory says why.

use crate::violation::Violation;

use super::RULE;

const ENTRY: &str = "[[IgnoredVulns]]";

/// Each `[[IgnoredVulns]]` table, up to the next table, holds a non-empty `reason`.
pub fn judge(path: &str, text: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    let mut open: Option<(usize, bool)> = None;
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('[') {
            violations.extend(close(path, open.take()));
            open = (line == ENTRY).then_some((index + 1, false));
        } else if let Some((_, reasoned)) = open.as_mut() {
            *reasoned |= is_reason(line);
        }
    }
    violations.extend(close(path, open));
    violations
}

fn close(path: &str, entry: Option<(usize, bool)>) -> Option<Violation> {
    match entry {
        Some((line, false)) => Some(Violation::new(
            path,
            line,
            RULE,
            "an ignored advisory without `reason`",
        )),
        _ => None,
    }
}

fn is_reason(line: &str) -> bool {
    line.strip_prefix("reason")
        .map(str::trim_start)
        .and_then(|rest| rest.strip_prefix('='))
        .map(str::trim_start)
        .and_then(|value| value.strip_prefix('"'))
        .is_some_and(|value| !value.starts_with('"'))
}

#[cfg(test)]
mod tests {
    use super::judge;

    #[test]
    fn an_empty_file_passes() {
        assert_eq!(judge("osv-scanner.toml", "").len(), 0);
    }

    #[test]
    fn an_entry_with_a_reason_passes() {
        let text = "[[IgnoredVulns]]\nid = \"RUSTSEC-1\"\nreason = \"unused\"\n";
        assert_eq!(judge("osv-scanner.toml", text).len(), 0);
    }

    #[test]
    fn an_entry_without_a_reason_fails_at_its_header() {
        let text = "[[IgnoredVulns]]\nid = \"RUSTSEC-1\"\n\n[[IgnoredVulns]]\nid = \"RUSTSEC-2\"\nreason = \"\"\n";
        let violations = judge("osv-scanner.toml", text);
        assert_eq!(
            violations
                .iter()
                .map(|violation| violation.line)
                .collect::<Vec<_>>(),
            [1, 4]
        );
    }
}
