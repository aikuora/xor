//! The catalog check over migrations, against a real database in a container: tenancy columns and
//! forced row-level security on every table, an application role with no ownership or bypass, and
//! an action record that only grows until its retention period expires.

mod common;

use anyhow::Result;
use common::{Expected, assert_fails, assert_passes};

const CHECK: &str = "catalog";
const UNIT: &str = "services/conductor";

fn fails_with(case: &str, rule: &'static str, mentioned: &'static str) -> Result<()> {
    assert_fails(
        CHECK,
        case,
        &Expected {
            rule,
            path: Some(UNIT),
            line: None,
            mentions: Some(mentioned),
        },
    )
}

#[test]
fn passes_on_migrations_that_keep_every_rule() -> Result<()> {
    assert_passes(CHECK, "pass")
}

#[test]
fn fails_on_a_table_without_project_id() -> Result<()> {
    fails_with(
        "fail-table-without-project-id",
        "missing-project-id",
        "audit_note",
    )
}

#[test]
fn fails_on_a_table_with_org_id_whose_policy_ignores_it() -> Result<()> {
    fails_with(
        "fail-org-id-not-in-policy",
        "org-id-not-in-policy",
        "organization_member",
    )
}

#[test]
fn fails_on_a_table_without_row_level_security() -> Result<()> {
    fails_with("fail-rls-not-enabled", "rls-not-forced", "project_note")
}

#[test]
fn fails_on_a_table_whose_row_level_security_is_not_forced() -> Result<()> {
    fails_with("fail-rls-not-forced", "rls-not-forced", "project_note")
}

#[test]
fn fails_on_a_restricted_table_whose_policy_allows_another_role() -> Result<()> {
    fails_with(
        "fail-restricted-table-allows-other-role",
        "restricted-table-role",
        "seal",
    )
}

#[test]
fn fails_on_an_application_role_privilege_over_the_migrations_table() -> Result<()> {
    fails_with(
        "fail-application-role-on-migrations-table",
        "migrations-table-privilege",
        "_sqlx_migrations",
    )
}

#[test]
fn fails_on_an_application_role_that_owns_a_table() -> Result<()> {
    fails_with(
        "fail-application-role-owns-table",
        "application-role-owns-table",
        "project_note",
    )
}

#[test]
fn fails_on_a_superuser_application_role() -> Result<()> {
    fails_with(
        "fail-application-role-superuser",
        "application-role-superuser",
        "xor_conductor",
    )
}

#[test]
fn fails_on_an_application_role_that_bypasses_row_level_security() -> Result<()> {
    fails_with(
        "fail-application-role-bypassrls",
        "application-role-bypassrls",
        "xor_conductor",
    )
}

#[test]
fn fails_on_a_record_privilege_beyond_insert_and_select() -> Result<()> {
    fails_with(
        "fail-application-role-record-privilege",
        "record-privilege",
        "record_content",
    )
}

#[test]
fn fails_when_an_entry_can_be_updated() -> Result<()> {
    fails_with(
        "fail-record-entry-update-allowed",
        "record-entry-update",
        "record_entry",
    )
}

#[test]
fn fails_when_the_record_can_be_truncated() -> Result<()> {
    fails_with(
        "fail-record-entry-truncate-allowed",
        "record-entry-truncate",
        "record_entry",
    )
}

#[test]
fn fails_when_an_entry_younger_than_the_retention_period_is_deleted() -> Result<()> {
    fails_with(
        "fail-young-entry-deleted",
        "record-entry-delete-young",
        "record_entry",
    )
}

#[test]
fn fails_when_the_retention_role_cannot_delete_an_expired_entry() -> Result<()> {
    fails_with(
        "fail-retention-cannot-delete-old-entry",
        "retention-delete-refused",
        "record_entry",
    )
}

#[test]
fn fails_when_the_application_role_deletes_content() -> Result<()> {
    fails_with(
        "fail-application-role-deletes-content",
        "content-delete-by-application",
        "record_content",
    )
}

#[test]
fn fails_when_the_erasure_function_fails() -> Result<()> {
    fails_with(
        "fail-erasure-function-fails",
        "erasure-function-failed",
        "erase_record_content",
    )
}
