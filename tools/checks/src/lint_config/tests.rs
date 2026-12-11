use super::{is_config_below_root, judge_member};

#[test]
fn root_configuration_is_allowed() {
    assert!(!is_config_below_root("clippy.toml"));
    assert!(!is_config_below_root("rustfmt.toml"));
}

#[test]
fn configuration_below_the_root_is_not() {
    assert!(is_config_below_root("tools/checks/clippy.toml"));
    assert!(is_config_below_root("tools/checks/.rustfmt.toml"));
    assert!(is_config_below_root("tools/checks/.cargo/config.toml"));
    assert!(is_config_below_root(".cargo/config.toml"));
}

#[test]
fn other_files_named_config_are_not_lint_configuration() {
    assert!(!is_config_below_root("services/conductor/config.toml"));
}

#[test]
fn a_member_inheriting_the_lints_passes() {
    assert_eq!(
        judge_member(
            "a/Cargo.toml",
            "[package]\nname = \"a\"\n\n[lints]\nworkspace = true\n"
        ),
        [] as [crate::violation::Violation; 0]
    );
}

#[test]
fn an_empty_member_lacks_the_lints() {
    assert_eq!(judge_member("a/Cargo.toml", "").len(), 1);
}

#[test]
fn a_member_with_its_own_lints_fails() {
    let text = "[lints]\nworkspace = true\n\n[lints.clippy]\nunwrap_used = \"allow\"\n";
    assert_eq!(judge_member("a/Cargo.toml", text).len(), 1);
}

#[test]
fn a_key_beside_workspace_fails() {
    let text = "[lints]\nworkspace = true\nrust = { unsafe_code = \"allow\" }\n";
    assert_eq!(judge_member("a/Cargo.toml", text).len(), 1);
}
