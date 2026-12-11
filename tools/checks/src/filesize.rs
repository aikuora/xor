//! A code file has at most 400 lines without its tests.

use std::path::Path;

use crate::error::CheckError;
use crate::sources::{self, lines_without_tests};
use crate::violation::Violation;

#[cfg(test)]
mod tests;

pub const RULE: &str = "filesize";
const MAX_LINES: usize = 400;

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let mut violations = Vec::new();
    for file in sources::code_without_tests(root)? {
        violations.extend(judge(&file.relative, &file.read()?));
    }
    Ok(violations)
}

pub fn judge(path: &str, text: &str) -> Option<Violation> {
    let lines = lines_without_tests(text);
    (lines > MAX_LINES).then(|| {
        Violation::new(
            path,
            0,
            RULE,
            format!("{lines} lines without tests, over the limit of {MAX_LINES}"),
        )
    })
}
