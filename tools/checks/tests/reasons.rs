//! Every suppression of a check carries its reason on the same line.

mod common;

use anyhow::Result;
use common::{Expected, assert_fails, assert_passes};

const CHECK: &str = "reasons";
const SOURCE: &str = "crates/sample/src/lib.rs";
const DENY_CONFIGURATION: &str = "deny.toml";

fn fails_at(case: &str, path: &'static str, line: u32) -> Result<()> {
    assert_fails(
        CHECK,
        case,
        &Expected {
            rule: CHECK,
            path: Some(path),
            line: Some(line),
            mentions: None,
        },
    )
}

#[test]
fn passes_when_every_suppression_has_its_reason() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn fails_on_allow_without_reason() -> Result<()> {
    fails_at("fail-allow-without-reason", SOURCE, 4)
}

#[test]
fn fails_on_expect_without_reason() -> Result<()> {
    fails_at("fail-expect-without-reason", SOURCE, 4)
}

#[test]
fn fails_on_inner_allow_without_reason() -> Result<()> {
    fails_at("fail-inner-allow-without-reason", SOURCE, 2)
}

#[test]
fn fails_on_inner_expect_without_reason() -> Result<()> {
    fails_at("fail-inner-expect-without-reason", SOURCE, 2)
}

#[test]
fn fails_on_jscpd_ignore_without_reason() -> Result<()> {
    fails_at("fail-jscpd-ignore-without-reason", SOURCE, 3)
}

#[test]
fn fails_on_lizard_forgives_without_reason() -> Result<()> {
    fails_at("fail-lizard-forgives-without-reason", SOURCE, 4)
}

#[test]
fn fails_on_betterleaks_allow_without_reason() -> Result<()> {
    fails_at("fail-betterleaks-allow-without-reason", SOURCE, 4)
}

#[test]
fn fails_on_an_ignored_advisory_without_reason() -> Result<()> {
    fails_at("fail-advisory-ignore-without-reason", DENY_CONFIGURATION, 3)
}

#[test]
fn fails_on_a_skipped_ban_without_reason() -> Result<()> {
    fails_at("fail-bans-skip-without-reason", DENY_CONFIGURATION, 8)
}

#[test]
fn fails_on_a_license_exception_without_reason() -> Result<()> {
    fails_at(
        "fail-license-exception-without-reason",
        DENY_CONFIGURATION,
        14,
    )
}
