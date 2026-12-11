//! The file-size limit: at most 400 lines per source file, tests excluded.

mod common;

use anyhow::Result;
use common::{Expected, assert_fails, assert_passes};

const CHECK: &str = "filesize";

#[test]
fn passes_at_400_lines_when_only_tests_go_beyond() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn fails_on_a_source_file_of_401_lines() -> Result<()> {
    assert_fails(
        CHECK,
        "fail-over-400-lines",
        &Expected {
            rule: CHECK,
            path: Some("crates/sample/src/lib.rs"),
            line: None,
            mentions: None,
        },
    )
}

#[test]
fn fails_on_401_lines_outside_the_test_module() -> Result<()> {
    assert_fails(
        CHECK,
        "fail-over-400-lines-beside-a-test-module",
        &Expected {
            rule: CHECK,
            path: Some("crates/sample/src/lib.rs"),
            line: None,
            mentions: None,
        },
    )
}
