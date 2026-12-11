//! Lint configuration lives only at the root: no lint or format file below it, and every member
//! inherits the workspace lints and adds none of its own.

mod common;

use anyhow::Result;
use common::{Expected, assert_fails, assert_passes};

const CHECK: &str = "lint-config";
const MEMBER_MANIFEST: &str = "crates/sample/Cargo.toml";

fn fails_in(case: &str, path: &'static str) -> Result<()> {
    assert_fails(
        CHECK,
        case,
        &Expected {
            rule: CHECK,
            path: Some(path),
            line: None,
            mentions: None,
        },
    )
}

#[test]
fn passes_with_configuration_only_at_the_root() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn fails_on_clippy_toml_below_the_root() -> Result<()> {
    fails_in("fail-clippy-toml-below-root", "crates/sample/clippy.toml")
}

#[test]
fn fails_on_dot_clippy_toml_below_the_root() -> Result<()> {
    fails_in(
        "fail-dot-clippy-toml-below-root",
        "crates/sample/.clippy.toml",
    )
}

#[test]
fn fails_on_rustfmt_toml_below_the_root() -> Result<()> {
    fails_in("fail-rustfmt-toml-below-root", "crates/sample/rustfmt.toml")
}

#[test]
fn fails_on_dot_rustfmt_toml_below_the_root() -> Result<()> {
    fails_in(
        "fail-dot-rustfmt-toml-below-root",
        "crates/sample/.rustfmt.toml",
    )
}

#[test]
fn fails_on_cargo_config_below_the_root() -> Result<()> {
    fails_in(
        "fail-cargo-config-below-root",
        "crates/sample/.cargo/config.toml",
    )
}

#[test]
fn fails_on_legacy_cargo_config_below_the_root() -> Result<()> {
    fails_in(
        "fail-legacy-cargo-config-below-root",
        "crates/sample/.cargo/config",
    )
}

#[test]
fn fails_on_a_member_that_does_not_inherit_workspace_lints() -> Result<()> {
    fails_in("fail-member-without-workspace-lints", MEMBER_MANIFEST)
}

#[test]
fn fails_on_a_member_with_its_own_lint_table() -> Result<()> {
    fails_in("fail-member-with-its-own-lint-table", MEMBER_MANIFEST)
}
