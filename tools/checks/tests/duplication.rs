//! The duplication limit: no block of more than 50 tokens repeated, tests excluded.

mod common;

use anyhow::Result;
use common::{Expected, assert_fails, assert_passes};

const CHECK: &str = "duplication";

#[test]
fn passes_when_a_block_is_repeated_only_in_tests() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn fails_on_a_block_repeated_in_two_source_files() -> Result<()> {
    assert_fails(
        CHECK,
        "fail-duplicated-block",
        &Expected {
            rule: CHECK,
            path: Some("crates/sample/src/"),
            line: None,
            mentions: None,
        },
    )
}
