use super::*;

fn issuers(list: &[&str]) -> Vec<String> {
    list.iter().map(|issuer| (*issuer).to_owned()).collect()
}

#[test]
fn a_named_project_trusting_https_issuers_is_accepted() {
    let project = NewProject::parse(
        "  acme notes ",
        &issuers(&["https://accounts.example", "https://login.example/tenant"]),
    )
    .unwrap();
    assert_eq!(project.name, "acme notes");
    assert_eq!(project.issuers.len(), 2);
}

#[test]
fn a_bad_name_is_refused() {
    let trusted = issuers(&["https://accounts.example"]);
    for name in ["", "   ", "a\u{7}b", &"x".repeat(NAME_MAX_CHARS + 1)] {
        assert!(NewProject::parse(name, &trusted).is_err(), "{name:?}");
    }
}

#[test]
fn bad_issuers_are_refused() {
    for list in [
        issuers(&[]),
        issuers(&["http://accounts.example"]),
        issuers(&["https://"]),
        issuers(&["https://accounts.example/a b"]),
        issuers(&["https://accounts.example", "https://accounts.example"]),
        issuers(&["https://a.example"; ISSUERS_MAX + 1]),
    ] {
        assert!(NewProject::parse("acme", &list).is_err(), "{list:?}");
    }
}

#[test]
fn an_invitation_is_a_path_below_the_platform() {
    assert_eq!(invitation_path("t0k3n"), "/invitations/t0k3n");
}
