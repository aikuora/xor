//! No block of more than 50 tokens is duplicated in code without tests, as jscpd measures it with
//! the repository's `.jscpd.json`.

use std::ffi::OsStr;
use std::path::Path;

use crate::error::CheckError;
use crate::violation::Violation;
use crate::{report, sources, tools};

pub const RULE: &str = "duplication";

pub fn run(root: &Path) -> Result<Vec<Violation>, CheckError> {
    // jscpd runs in the copy, so its configuration is named by an absolute path.
    let configuration = root
        .canonicalize()
        .map_err(|error| CheckError::file(root, error))?
        .join(".jscpd.json");
    sources::with_code_without_tests(
        root,
        |_| true,
        |copy, files| {
            if files.is_empty() {
                return Ok(Vec::new());
            }
            let jscpd = tools::pinned("jscpd")?;
            let mut args: Vec<&OsStr> = vec![
                "--config".as_ref(),
                configuration.as_os_str(),
                "--reporters".as_ref(),
                "xcode".as_ref(),
            ];
            args.extend(files.iter().map(OsStr::new));
            let output = tools::run(&jscpd, &args, copy)?;
            let violations = report::warnings(&String::from_utf8_lossy(&output.stdout), RULE, copy);
            report::judged("jscpd", &output, violations)
        },
    )
}
