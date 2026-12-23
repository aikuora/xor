//! The catalog rules that the first fixtures did not plant: each fails on its own migration.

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
fn fails_when_the_migrations_table_enters_row_level_security() -> Result<()> {
    fails_with(
        "fail-migrations-table-rls",
        "migrations-table-rls",
        "_sqlx_migrations",
    )
}

#[test]
fn fails_on_a_restricted_table_without_a_policy() -> Result<()> {
    fails_with(
        "fail-restricted-table-without-policy",
        "restricted-table-role",
        "seal",
    )
}

#[test]
fn fails_when_the_erasure_function_is_missing() -> Result<()> {
    fails_with(
        "fail-erasure-function-missing",
        "erasure-function-missing",
        "erase_record_content",
    )
}

#[test]
fn fails_when_the_application_role_updates_content() -> Result<()> {
    fails_with(
        "fail-content-update-by-application",
        "content-update-by-application",
        "record_content",
    )
}

#[test]
fn fails_when_the_application_role_truncates_content() -> Result<()> {
    fails_with(
        "fail-content-truncate-by-application",
        "content-truncate-by-application",
        "record_content",
    )
}

#[test]
fn fails_on_the_feed_isolated_by_its_project_rather_than_its_operator() -> Result<()> {
    fails_with(
        "fail-operator-table-without-operator-policy",
        "operator-id-not-in-policy",
        "event",
    )
}

#[test]
fn fails_on_a_table_with_project_id_whose_policy_ignores_it() -> Result<()> {
    fails_with(
        "fail-project-id-not-in-policy",
        "project-id-not-in-policy",
        "project_tag",
    )
}

#[test]
fn fails_when_a_second_permissive_policy_opens_the_table() -> Result<()> {
    fails_with(
        "fail-permissive-policy-opens-table",
        "project-id-not-in-policy",
        "project_note",
    )
}

#[test]
fn fails_when_a_policy_opens_the_table_through_a_group_role() -> Result<()> {
    fails_with(
        "fail-policy-through-a-group-role",
        "project-id-not-in-policy",
        "project_note",
    )
}

#[test]
fn fails_when_the_application_role_can_act_as_the_owner() -> Result<()> {
    fails_with(
        "fail-application-role-membership",
        "application-role-membership",
        "xor_migrator",
    )
}

#[test]
fn fails_on_a_view_that_bypasses_row_level_security() -> Result<()> {
    fails_with(
        "fail-view-bypasses-rls",
        "view-bypasses-rls",
        "every_project_note",
    )
}

#[test]
fn fails_when_the_application_role_may_maintain_the_record() -> Result<()> {
    fails_with(
        "fail-record-maintain-privilege",
        "record-privilege",
        "MAINTAIN",
    )
}
