use super::{deny_entries, judge_in_crate};
use crate::violation::Violation;

/// The suppressions of a code file that belongs to no crate.
fn judge(path: &str, text: &str) -> Vec<Violation> {
    judge_in_crate(path, None, text)
}

const ALLOW: &str = concat!("#[", "allow(dead_code)]");
const EXPECT_WITH_REASON: &str = concat!(
    "#[",
    "expect(dead_code, reason = \"kept for the next release\")]"
);
const JSCPD: &str = concat!("// jscpd", ":ignore-start");

#[test]
fn an_empty_file_has_no_suppression() {
    assert_eq!(judge("a.rs", ""), [] as [crate::violation::Violation; 0]);
}

#[test]
fn a_lint_attribute_without_a_reason_fails() {
    let violations = judge("a.rs", &format!("{ALLOW}\nfn unused() {{}}\n"));
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].line, 1);
}

#[test]
fn a_lint_attribute_with_a_reason_passes() {
    assert_eq!(
        judge("a.rs", &format!("{EXPECT_WITH_REASON}\nfn unused() {{}}\n")),
        [] as [crate::violation::Violation; 0]
    );
}

#[test]
fn an_empty_reason_fails() {
    let text = concat!("#[", "expect(dead_code, reason = \"\")]\n");
    assert_eq!(judge("a.rs", text).len(), 1);
}

#[test]
fn a_reason_rustfmt_moved_to_another_line_passes() {
    let text = concat!(
        "#[",
        "expect(\n    clippy::dead_code,\n    reason = \"kept for the next release\"\n)]\n"
    );
    assert_eq!(judge("a.rs", text), [] as [crate::violation::Violation; 0]);
}

#[test]
fn a_comment_marker_needs_a_reason_after_it() {
    assert_eq!(judge("a.rs", &format!("{JSCPD}\n")).len(), 1);
    assert_eq!(
        judge("a.rs", &format!("{JSCPD} -- generated tables\n")),
        [] as [crate::violation::Violation; 0]
    );
    assert_eq!(judge("a.rs", &format!("{JSCPD} --  \n")).len(), 1);
}

#[test]
fn deny_entries_need_a_reason() {
    let text = "[advisories]\nignore = [\n  \"RUSTSEC-2026-0001\",\n  { id = \"RUSTSEC-2026-0002\", reason = \"not reachable\" },\n]\n";
    let violations = deny_entries::judge("deny.toml", text);
    assert_eq!(violations.len(), 1);
    assert_eq!(violations[0].line, 3);
}

#[test]
fn deny_arrays_outside_their_section_are_not_suppressions() {
    let text = "[graph]\nignore = [\n  \"anything\",\n]\n";
    assert_eq!(
        deny_entries::judge("deny.toml", text),
        [] as [crate::violation::Violation; 0]
    );
}

#[test]
fn a_license_exception_without_reason_fails() {
    let text = "[licenses]\nexceptions = [\n  { crate = \"ring\", allow = [\"OpenSSL\"] },\n]\n";
    assert_eq!(deny_entries::judge("deny.toml", text).len(), 1);
}

#[test]
fn a_one_line_array_is_judged_too() {
    let text = "[advisories]\nignore = [\"RUSTSEC-2026-0001\"]\n";
    assert_eq!(deny_entries::judge("deny.toml", text).len(), 1);
    assert_eq!(
        deny_entries::judge("deny.toml", "[advisories]\nignore = []\n"),
        [] as [crate::violation::Violation; 0]
    );
}

#[test]
fn a_lint_attribute_under_a_condition_is_judged_too() {
    let text = concat!("#[", "cfg_attr(test, ", "expect(dead_code))]\n");
    assert_eq!(judge("a.rs", text).len(), 1);
}

#[test]
fn a_condition_without_a_lint_attribute_is_not_a_suppression() {
    let text = concat!("#[", "cfg_attr(test, derive(Debug))]\n");
    assert_eq!(judge("a.rs", text).len(), 0);
}
