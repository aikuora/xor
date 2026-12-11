//! The cyclomatic-complexity limit: at most 10 per function, tests excluded.

mod common;

use anyhow::Result;
use common::{Expected, assert_fails, assert_passes};

const CHECK: &str = "complexity";

#[test]
fn passes_at_complexity_10_when_only_tests_go_beyond() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn fails_on_a_function_of_complexity_11() -> Result<()> {
    assert_fails(
        CHECK,
        "fail-cyclomatic-complexity",
        &Expected {
            rule: CHECK,
            path: Some("crates/sample/src/lib.rs"),
            line: None,
            mentions: Some("classify"),
        },
    )
}
