//! cargo-deny's own suppressions: ignored advisories, skipped bans and license exceptions.

use crate::violation::Violation;

use super::RULE;

/// The arrays of `deny.toml` whose entries suppress a finding, by section.
const SUPPRESSIONS: [(&str, &str); 4] = [
    ("[advisories]", "ignore"),
    ("[bans]", "skip"),
    ("[bans]", "skip-tree"),
    ("[licenses]", "exceptions"),
];

/// An entry is a table with a non-empty `reason`; a bare string has no room for one.
pub fn judge(path: &str, text: &str) -> Vec<Violation> {
    let mut scanner = Scanner {
        path,
        section: "",
        open_array: None,
        violations: Vec::new(),
    };
    for (index, line) in text.lines().enumerate() {
        scanner.read(index + 1, line.trim());
    }
    scanner.violations
}

/// Reads `deny.toml` line by line, knowing its section and the suppression array it is inside.
struct Scanner<'a> {
    path: &'a str,
    section: &'a str,
    open_array: Option<&'a str>,
    violations: Vec<Violation>,
}

impl<'a> Scanner<'a> {
    fn read(&mut self, number: usize, line: &'a str) {
        if let Some(key) = self.open_array {
            if line.starts_with(']') {
                self.open_array = None;
            } else {
                self.judge_entry(number, key, line);
            }
        } else if line.starts_with('[') {
            self.section = line;
        } else if let Some((key, rest)) = opened_suppression(self.section, line) {
            self.judge_entry(
                number,
                key,
                rest.trim_end_matches(']').trim().trim_end_matches(','),
            );
            if !rest.trim_end().ends_with(']') {
                self.open_array = Some(key);
            }
        }
    }

    fn judge_entry(&mut self, number: usize, key: &str, entry: &str) {
        if is_entry_without_reason(entry) {
            self.violations.push(Violation::new(
                self.path,
                number,
                RULE,
                format!("an entry of `{key}` without `reason`"),
            ));
        }
    }
}

/// The key of a suppression array the line opens, and what follows its `[` on the same line.
fn opened_suppression<'a>(section: &str, line: &'a str) -> Option<(&'a str, &'a str)> {
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    let rest = value.trim_start().strip_prefix('[')?;
    let suppresses = SUPPRESSIONS
        .iter()
        .any(|(owner, name)| *owner == section && *name == key);
    suppresses.then_some((key, rest))
}

fn is_entry_without_reason(entry: &str) -> bool {
    if entry.starts_with('"') {
        return true;
    }
    entry.starts_with('{') && !entry.contains("reason")
}
