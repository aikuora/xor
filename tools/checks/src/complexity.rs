//! No function has a cyclomatic complexity over 10, measured by lizard on code without tests.

use std::path::Path;

use crate::error::CheckError;
use crate::violation::Violation;
use crate::{report, sources, tools};

pub const RULE: &str = "complexity";

/// lizard comes through uv at this version, the one the standards pin.
// renovate: datasource=pypi depName=lizard
const LIZARD: &str = "lizard==1.26.1";
const MAX_COMPLEXITY: &str = "10";
/// The languages lizard measures among the repository's code.
const MEASURED: [&str; 7] = ["rs", "ts", "tsx", "js", "jsx", "mjs", "py"];

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    let measured = |file: &sources::RepoFile| {
        MEASURED
            .iter()
            .any(|extension| file.relative.ends_with(&format!(".{extension}")))
    };
    sources::with_code_without_tests(root, measured, |copy, files| {
        if files.is_empty() {
            return Ok(Vec::new());
        }
        let uv = tools::pinned("uv")?;
        let mut args = vec![
            "tool",
            "run",
            "--from",
            LIZARD,
            "lizard",
            "-C",
            MAX_COMPLEXITY,
            "-w",
        ];
        args.extend(files.iter().map(String::as_str));
        let output = tools::run(&uv, &args, copy)?;
        let violations = report::warnings(&String::from_utf8_lossy(&output.stdout), RULE, copy);
        report::judged("lizard", &output, violations)
    })
}
