//! The examples' published ranges: each example has its own version and names a range of
//! `@aikuora/xor` a published version satisfies, asked of a stand-in registry where 0.1.0 and
//! 0.2.0 are published.

mod common;

use anyhow::Result;
use common::{Expected, assert_fails, assert_passes};

const CHECK: &str = "published";

fn fails_in(case: &str, path: &'static str, mentions: &'static str) -> Result<()> {
    assert_fails(
        CHECK,
        case,
        &Expected {
            rule: CHECK,
            path: Some(path),
            line: None,
            mentions: Some(mentions),
        },
    )
}

#[test]
fn passes_when_a_published_version_satisfies_each_range() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn fails_on_an_example_whose_range_no_published_version_satisfies() -> Result<()> {
    fails_in(
        "fail-unpublished-range",
        "examples/planted/xor/package.json",
        "^99.0.0",
    )
}

#[test]
fn fails_on_an_example_that_names_the_workspace_instead_of_a_range() -> Result<()> {
    fails_in(
        "fail-workspace-range",
        "examples/linked/xor/package.json",
        "workspace:*",
    )
}

#[test]
fn fails_on_an_example_without_its_own_version() -> Result<()> {
    fails_in(
        "fail-no-version",
        "examples/unversioned/xor/package.json",
        "no version",
    )
}

#[test]
fn fails_on_an_example_that_names_no_range_of_the_sdk() -> Result<()> {
    fails_in(
        "fail-no-sdk-range",
        "examples/unnamed/xor/package.json",
        "@aikuora/xor",
    )
}
