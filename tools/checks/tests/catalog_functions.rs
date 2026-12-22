//! The catalog rules of functions that run with their owner's rights: each fails on its own
//! migration, planted over the passing fixture's work function.

#[expect(
    dead_code,
    reason = "each test binary uses only part of the shared harness"
)]
mod common;

use anyhow::Result;
use common::{Expected, assert_fails};

const CHECK: &str = "catalog";

fn fails_with(case: &str, rule: &'static str, mentioned: &'static str) -> Result<()> {
    assert_fails(
        CHECK,
        case,
        &Expected {
            rule,
            path: Some("services/conductor"),
            line: None,
            mentions: Some(mentioned),
        },
    )
}

#[test]
fn fails_on_a_function_with_its_owners_rights_that_is_neither_erasure_nor_work() -> Result<()> {
    fails_with(
        "fail-definer-function-unknown",
        "definer-function",
        "count_notes",
    )
}

#[test]
fn fails_when_the_named_work_function_is_missing() -> Result<()> {
    fails_with(
        "fail-work-function-missing",
        "work-function-missing",
        "projects_with_work",
    )
}

#[test]
fn fails_when_anyone_may_execute_the_work_function() -> Result<()> {
    fails_with(
        "fail-work-function-public",
        "work-function-callers",
        "PUBLIC",
    )
}

#[test]
fn fails_when_anyone_may_execute_a_second_work_function() -> Result<()> {
    fails_with(
        "fail-second-work-function-public",
        "work-function-callers",
        "projects_with_drafts",
    )
}

#[test]
fn fails_when_the_work_function_returns_more_than_ids() -> Result<()> {
    fails_with(
        "fail-work-function-returns-rows",
        "work-function-shape",
        "projects_with_work",
    )
}

#[test]
fn fails_when_the_work_role_reads_a_whole_table() -> Result<()> {
    fails_with(
        "fail-work-role-reads-table",
        "work-role-privilege",
        "project_note",
    )
}

#[test]
fn fails_when_the_application_role_can_act_as_the_work_role() -> Result<()> {
    fails_with("fail-work-role-reachable", "work-role", "xor_work")
}
