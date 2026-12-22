//! Suppressions the first fixtures did not plant: a skipped ban tree, an advisory osv-scanner
//! ignores, and guarded lints silenced outside the crate or the file allowed to silence them.

#[expect(
    dead_code,
    reason = "each test binary uses only part of the shared harness"
)]
mod common;

use anyhow::Result;
use common::{Expected, assert_fails};

const CHECK: &str = "reasons";

#[test]
fn fails_on_a_skipped_ban_tree_without_reason() -> Result<()> {
    assert_fails(
        CHECK,
        "fail-bans-skip-tree-without-reason",
        &Expected {
            rule: CHECK,
            path: Some("deny.toml"),
            line: Some(8),
            mentions: Some("skip-tree"),
        },
    )
}

#[test]
fn fails_on_an_ignored_advisory_without_reason() -> Result<()> {
    assert_fails(
        CHECK,
        "fail-osv-ignore-without-reason",
        &Expected {
            rule: CHECK,
            path: Some("osv-scanner.toml"),
            line: Some(1),
            mentions: None,
        },
    )
}

#[test]
fn fails_on_printing_allowed_outside_a_command_line() -> Result<()> {
    assert_fails(
        "reasons",
        "fail-exception-outside-its-crate",
        &Expected {
            rule: "exception-outside-its-crate",
            path: Some("crates/sample/src/lib.rs"),
            line: None,
            mentions: Some("clippy::print_stdout"),
        },
    )
}

#[test]
fn fails_on_unsafe_code_allowed_outside_the_kept_components_adapter() -> Result<()> {
    assert_fails(
        "reasons",
        "fail-unsafe-code-outside-its-file",
        &Expected {
            rule: "exception-outside-its-crate",
            path: Some("services/sandbox/src/lib.rs"),
            line: Some(4),
            mentions: Some("unsafe_code"),
        },
    )
}

#[test]
fn deny_fails_when_rig_core_brings_its_own_http_client() -> Result<()> {
    assert_fails(
        "deny",
        "fail-rig-core-with-its-own-http-client",
        &Expected {
            rule: "feature-banned",
            path: None,
            line: None,
            mentions: Some("reqwest"),
        },
    )
}
