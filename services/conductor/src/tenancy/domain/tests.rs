use super::*;

use crate::ids::ProjectId;

const TICKET: &str = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b";

fn providers(list: &[&str]) -> Vec<(String, String)> {
    list.iter()
        .map(|issuer| ((*issuer).to_owned(), "xor-platform".to_owned()))
        .collect()
}

#[test]
fn a_named_project_trusting_https_issuers_is_accepted() {
    let project = NewProject::parse(
        "  acme notes ",
        &providers(&["https://accounts.example", "https://login.example/tenant"]),
        Issuers::Https,
    )
    .unwrap();
    assert_eq!(project.name, "acme notes");
    assert_eq!(project.providers.len(), 2);
    assert_eq!(project.providers[1].client_id, "xor-platform");
}

#[test]
fn a_team_project_may_trust_no_provider_and_an_invitation_one_must_trust_one() {
    let team = NewProject::parse_team("acme", &[], Issuers::Https).unwrap();
    assert!(team.team && team.providers.is_empty());
    assert!(NewProject::parse("acme", &[], Issuers::Https).is_err());
    let trusted = providers(&["https://accounts.example"]);
    assert!(
        !NewProject::parse("acme", &trusted, Issuers::Https)
            .unwrap()
            .team
    );
    assert!(
        NewProject::parse_team("acme", &trusted, Issuers::Https)
            .unwrap()
            .team
    );
    let many: Vec<String> = (0..=ISSUERS_MAX)
        .map(|at| format!("https://accounts{at}.example"))
        .collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(NewProject::parse_team("acme", &providers(&many), Issuers::Https).is_err());
    assert!(NewProject::parse_team("", &[], Issuers::Https).is_err());
}

#[test]
fn a_bad_name_is_refused() {
    let trusted = providers(&["https://accounts.example"]);
    for name in ["", "   ", "a\u{7}b", &"x".repeat(NAME_MAX_CHARS + 1)] {
        assert!(
            NewProject::parse(name, &trusted, Issuers::Https).is_err(),
            "{name:?}"
        );
    }
}

#[test]
fn bad_issuers_are_refused() {
    let long = format!("https://{}", "a".repeat(protocol::ISSUER_MAX_CHARS));
    for list in [
        providers(&[]),
        providers(&["http://accounts.example"]),
        providers(&["http://localhost.evil.example"]),
        providers(&["http://localhost:0"]),
        providers(&["http://localhost:65536"]),
        providers(&["http://localhost:5556@evil.example"]),
        providers(&["https://"]),
        providers(&["https://accounts.example/a b"]),
        providers(&[&long]),
        providers(&["https://accounts.example", "https://accounts.example"]),
        providers(&["https://a.example"; ISSUERS_MAX + 1]),
    ] {
        for allowed in [Issuers::Https, Issuers::Local] {
            assert!(
                NewProject::parse("acme", &list, allowed).is_err(),
                "{list:?}"
            );
        }
    }
}

#[test]
fn a_local_issuer_is_trusted_only_where_the_operator_allows_it() {
    for issuer in [
        "http://localhost",
        "http://localhost:5556",
        "http://localhost:5556/dex",
    ] {
        let local = providers(&[issuer]);
        assert!(
            NewProject::parse("acme", &local, Issuers::Local).is_ok(),
            "{issuer}"
        );
        let refused = NewProject::parse("acme", &local, Issuers::Https).unwrap_err();
        assert!(refused.contains("local issuer"), "{refused}");
        assert!(is_issuer(issuer), "{issuer}");
    }
}

#[test]
fn a_client_id_is_printable_without_whitespace_and_bounded() {
    let issuer = "https://accounts.example";
    assert!(Provider::parse(issuer, "xor.platform-1_a:b", Issuers::Https).is_ok());
    let long = "c".repeat(protocol::CLIENT_ID_MAX_CHARS + 1);
    for client_id in [
        "",
        "two words",
        "tab\there",
        "bell\u{7}",
        "line\n",
        long.as_str(),
    ] {
        assert!(
            Provider::parse(issuer, client_id, Issuers::Https).is_err(),
            "{client_id:?}"
        );
    }
}

#[test]
fn a_secret_is_sealed_and_stored_only_while_none_is_stored() {
    let waiting = SecretState {
        ticket: Some(TICKET.to_owned()),
        stored: false,
    };
    assert_eq!(waiting.sealable(), Ok(()));
    assert_eq!(waiting.accepts(TICKET), Ok(()));
    assert_eq!(waiting.accepts(&TICKET.to_uppercase()), Ok(()));
    let stored = SecretState {
        ticket: Some(TICKET.to_owned()),
        stored: true,
    };
    assert_eq!(stored.sealable(), Err(SecretRefusal::Stored));
    assert_eq!(stored.accepts(TICKET), Err(SecretRefusal::Stored));
}

#[test]
fn a_secret_is_accepted_only_with_the_ticket_issued_for_it() {
    let other = "00000000-0000-4000-8000-000000000001";
    let waiting = SecretState {
        ticket: Some(TICKET.to_owned()),
        stored: false,
    };
    assert_eq!(waiting.accepts(other), Err(SecretRefusal::OtherTicket));
    let spent = SecretState {
        ticket: None,
        stored: false,
    };
    assert_eq!(spent.accepts(TICKET), Err(SecretRefusal::OtherTicket));
}

#[test]
fn a_sign_in_needs_a_client_id_and_a_stored_secret() {
    let client = |client_id: Option<&str>, secret_stored| ProviderClient {
        client_id: client_id.map(str::to_owned),
        secret_stored,
    };
    assert_eq!(client(Some("xor"), true).for_sign_in(), Some("xor"));
    assert_eq!(client(Some("xor"), false).for_sign_in(), None);
    assert_eq!(client(None, true).for_sign_in(), None);
}

#[test]
fn an_invitation_is_a_page_of_its_projects_console() {
    let project = ProjectId::parse("0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01").unwrap();
    assert_eq!(
        invitation_path(&project, "t0k3n"),
        "/console/0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01/invitations/t0k3n"
    );
}

#[test]
fn an_app_is_known_only_by_the_secret_it_was_given() {
    let secret = |kept: &[u8], presented: &[u8]| AppSecret {
        issuer: "https://accounts.acme.example".to_owned(),
        kept: kept.to_vec(),
        presented: presented.to_vec(),
        added: 0,
    };
    assert!(secret(&[7; 32], &[7; 32]).matches());
    let mut other = [7; 32];
    other[31] = 8;
    assert!(!secret(&[7; 32], &other).matches());
    assert!(!secret(&[7; 32], &[7; 31]).matches());
    assert!(!secret(&[], &[]).matches());
}

#[test]
fn an_app_is_a_client_id_at_an_issuer() {
    assert!(is_app("https://accounts.acme.example", "notes-web"));
    for (issuer, client_id) in [
        ("accounts.google.com", "notes-web"),
        ("https://accounts.acme.example", ""),
        ("https://accounts.acme.example", "notes web"),
        ("https://accounts.acme.example", &*"n".repeat(256)),
    ] {
        assert!(!is_app(issuer, client_id), "{issuer} {client_id}");
    }
}

#[test]
fn a_deploy_credential_names_only_a_person_of_an_issuer_the_project_trusts() {
    let trusted = [
        "https://team.acme.example".to_owned(),
        "https://accounts.acme.example".to_owned(),
    ];
    for issuer in &trusted {
        assert_eq!(deployer((issuer, "248289761001"), &trusted), Ok(()));
    }
    assert_eq!(
        deployer(("https://evil.example", "248289761001"), &trusted),
        Err(DeployerRefusal::Untrusted)
    );
    assert_eq!(
        deployer(("https://team.acme.example/", "248289761001"), &trusted),
        Err(DeployerRefusal::Untrusted)
    );
    assert_eq!(
        deployer(("https://team.acme.example", "1"), &[]),
        Err(DeployerRefusal::Untrusted)
    );
    let long = "s".repeat(SUBJECT_MAX_CHARS + 1);
    for subject in ["", "with\nnewline", "nul\0", long.as_str()] {
        assert_eq!(
            deployer(("https://team.acme.example", subject), &trusted),
            Err(DeployerRefusal::Subject),
            "{subject:?}"
        );
    }
    let longest = "s".repeat(SUBJECT_MAX_CHARS);
    assert_eq!(
        deployer(("https://team.acme.example", &longest), &trusted),
        Ok(())
    );
}
