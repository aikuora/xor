use super::*;

const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const SECRET: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

#[test]
fn a_cookie_holds_its_project_then_a_random_value() {
    let cookie = Cookie::parse(&format!("{PROJECT}.{}", SECRET.to_uppercase())).unwrap();
    assert_eq!(cookie.project.as_str(), PROJECT);
    assert_eq!(cookie.secret, SECRET);
    assert_eq!(cookie.value(), format!("{PROJECT}.{SECRET}"));
    for text in [
        "",
        SECRET,
        &format!("{PROJECT}."),
        &format!(".{SECRET}"),
        &format!("{PROJECT}.{SECRET}.x"),
        &format!("{PROJECT}-{SECRET}"),
        &format!("nope.{SECRET}"),
    ] {
        assert!(Cookie::parse(text).is_none(), "{text:?}");
    }
}

#[test]
fn a_session_lasts_at_most_twelve_hours() {
    assert_eq!(Lifetime::default().seconds(), 43_200);
    assert_eq!(Lifetime::new(60).map(Lifetime::seconds), Some(60));
    assert!(Lifetime::new(43_200).is_some());
    assert!(Lifetime::new(0).is_none());
    assert!(Lifetime::new(43_201).is_none());
}

#[test]
fn the_callback_is_below_the_platforms_address() {
    let address = Address::new("https://xor.acme.example".to_owned());
    assert_eq!(address.origin(), "https://xor.acme.example");
    assert_eq!(
        address.callback(),
        "https://xor.acme.example/v1/sign-in/callback"
    );
}

#[test]
fn only_so_many_refusals_of_a_person_are_recorded_per_period() {
    assert!(refusal_recorded(0));
    assert!(refusal_recorded(REFUSALS_MAX - 1));
    assert!(!refusal_recorded(REFUSALS_MAX));
}

#[test]
fn act_kinds_have_their_names_and_only_entering_a_credential_has_a_ticket() {
    for kind in ActKind::ALL {
        assert_eq!(ActKind::parse(kind.as_str()), Some(kind));
        assert_eq!(kind.has_ticket(), kind == ActKind::EnterCredential);
    }
    assert_eq!(ActKind::parse("delete_project"), None);
}

fn act(auth_time: Option<i64>, performed: bool, now: i64) -> ActState {
    ActState {
        kind: ActKind::RevokeCredential,
        created: 1000,
        auth_time,
        performed,
        now,
    }
}

#[test]
fn an_act_is_performed_within_five_minutes_of_a_sign_in_made_after_it() {
    assert_eq!(act(Some(1000), false, 1000).performable(), Ok(()));
    assert_eq!(act(Some(1010), false, 1310).performable(), Ok(()));
    assert_eq!(
        act(Some(1010), false, 1311).performable(),
        Err(ActRefusal::Stale)
    );
    assert_eq!(
        act(Some(999), false, 1000).performable(),
        Err(ActRefusal::NotReauthenticated)
    );
    assert_eq!(
        act(None, false, 1000).performable(),
        Err(ActRefusal::NotReauthenticated)
    );
    assert_eq!(
        act(Some(1010), true, 1010).performable(),
        Err(ActRefusal::Performed)
    );
}

#[test]
fn a_sign_in_for_an_act_counts_only_after_the_act_was_asked_for() {
    assert_eq!(act(None, false, 1000).accepts(1000), Ok(()));
    assert_eq!(
        act(None, false, 1000).accepts(999),
        Err(ActRefusal::NotReauthenticated)
    );
    assert_eq!(
        act(None, true, 1000).accepts(1000),
        Err(ActRefusal::Performed)
    );
}
