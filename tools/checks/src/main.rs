//! `checks <check> <root>`: judges the repository rooted at `<root>` and prints one line per
//! violation. Exit 0 when there is none, 1 when there are violations, 2 when the check cannot run.

mod catalog;
mod clippy;
mod complexity;
mod deny;
mod duplication;
mod error;
mod filesize;
mod layers;
mod lint_config;
mod published;
mod reasons;
mod report;
mod sources;
mod tools;
mod violation;

use std::path::Path;
use std::process::ExitCode;

use error::CheckError;
use violation::Violation;

const USAGE: &str = "usage: checks <filesize|reasons|lint-config|complexity|duplication|clippy|deny|catalog|layers|published> <root>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [check, root] = args.as_slice() else {
        report_error(USAGE);
        return ExitCode::from(2);
    };
    match run(check, Path::new(root)) {
        Ok(violations) if violations.is_empty() => ExitCode::SUCCESS,
        Ok(violations) => {
            report(&violations);
            ExitCode::from(1)
        }
        Err(error) => {
            report_error(&error.to_string());
            ExitCode::from(2)
        }
    }
}

type Check = fn(&Path) -> Result<Vec<Violation>, CheckError>;

const CHECKS: [(&str, Check); 10] = [
    (filesize::RULE, filesize::run),
    (reasons::RULE, reasons::run),
    (lint_config::RULE, lint_config::run),
    (complexity::RULE, complexity::run),
    (duplication::RULE, duplication::run),
    (clippy::RULE, clippy::run),
    (deny::RULE, deny::run),
    (catalog::RULE, catalog::run),
    (layers::RULE, layers::run),
    (published::RULE, published::run),
];

fn run(check: &str, root: &Path) -> Result<Vec<Violation>, CheckError> {
    let (_, judge) = CHECKS
        .iter()
        .find(|(name, _)| *name == check)
        .ok_or_else(|| CheckError::UnknownCheck(check.to_owned()))?;
    judge(root)
}

#[expect(
    clippy::print_stdout,
    reason = "the violations are the command's output to its user"
)]
fn report(violations: &[Violation]) {
    for violation in violations {
        println!("{violation}");
    }
}

#[expect(
    clippy::print_stderr,
    reason = "why a check cannot run is the command's error to its user"
)]
fn report_error(message: &str) {
    eprintln!("checks: {message}");
}
