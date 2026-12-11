//! The Rust lints, including the architecture rules Clippy enforces: no connection opened and no
//! telemetry emitted outside the crates allowed to, and nothing printed.

mod common;

use anyhow::Result;
use common::{Expected, assert_fails, assert_passes};

const CHECK: &str = "clippy";

fn fails_with(case: &str, lint: &'static str) -> Result<()> {
    assert_fails(
        CHECK,
        case,
        &Expected {
            rule: lint,
            path: Some("crates/sample/src/lib.rs"),
            line: None,
            mentions: None,
        },
    )
}

#[test]
fn passes_when_only_egress_connects_and_only_telemetry_emits() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn fails_on_unwrap_outside_tests() -> Result<()> {
    fails_with("fail-unwrap-used", "clippy::unwrap_used")
}

#[test]
fn fails_on_expect_outside_tests() -> Result<()> {
    fails_with("fail-expect-used", "clippy::expect_used")
}

#[test]
fn fails_on_a_function_over_60_lines() -> Result<()> {
    fails_with("fail-too-many-lines", "clippy::too_many_lines")
}

#[test]
fn fails_on_nesting_deeper_than_4() -> Result<()> {
    fails_with("fail-excessive-nesting", "clippy::excessive_nesting")
}

#[test]
fn fails_on_more_than_5_parameters() -> Result<()> {
    fails_with("fail-too-many-arguments", "clippy::too_many_arguments")
}

#[test]
fn fails_on_a_pedantic_lint() -> Result<()> {
    fails_with("fail-pedantic", "clippy::must_use_candidate")
}

#[test]
fn fails_on_unsafe_code() -> Result<()> {
    fails_with("fail-unsafe-code", "unsafe_code")
}

#[test]
fn fails_on_allow_instead_of_expect() -> Result<()> {
    fails_with("fail-allow-attributes", "clippy::allow_attributes")
}

#[test]
fn fails_on_a_suppression_without_reason() -> Result<()> {
    fails_with(
        "fail-allow-attributes-without-reason",
        "clippy::allow_attributes_without_reason",
    )
}

#[test]
fn fails_on_a_tracing_macro_outside_telemetry() -> Result<()> {
    fails_with("fail-disallowed-macros", "clippy::disallowed_macros")
}

#[test]
fn fails_on_a_standard_library_connection_outside_egress() -> Result<()> {
    fails_with("fail-disallowed-methods", "clippy::disallowed_methods")
}

#[test]
fn fails_on_a_runtime_connection_outside_egress() -> Result<()> {
    fails_with(
        "fail-disallowed-runtime-methods",
        "clippy::disallowed_methods",
    )
}

#[test]
fn fails_on_printing_to_standard_output() -> Result<()> {
    fails_with("fail-print-stdout", "clippy::print_stdout")
}

#[test]
fn fails_on_printing_to_standard_error() -> Result<()> {
    fails_with("fail-print-stderr", "clippy::print_stderr")
}

#[test]
fn fails_on_a_debugging_macro() -> Result<()> {
    fails_with("fail-dbg-macro", "clippy::dbg_macro")
}
