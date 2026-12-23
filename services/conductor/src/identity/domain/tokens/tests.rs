use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::*;

fn form(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
        .collect()
}

fn exchange(more: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut fields = form(&[
        ("grant_type", GRANT_TYPE),
        ("subject_token", "id.token.here"),
        ("subject_token_type", ID_TOKEN_TYPE),
    ]);
    fields.extend(form(more));
    fields
}

#[test]
fn an_exchange_takes_rfc_8693s_form_and_nothing_else() {
    assert_eq!(subject_token(&exchange(&[])), Ok("id.token.here"));
    let asked = exchange(&[("requested_token_type", ACCESS_TOKEN_TYPE)]);
    assert_eq!(subject_token(&asked), Ok("id.token.here"));
    for extra in [
        "resource",
        "audience",
        "scope",
        "actor_token",
        "actor_token_type",
    ] {
        let refused = exchange(&[(extra, "x")]);
        assert_eq!(
            subject_token(&refused),
            Err(OAuthError::InvalidRequest),
            "{extra}"
        );
    }
    let other_kind = exchange(&[("requested_token_type", ID_TOKEN_TYPE)]);
    assert_eq!(subject_token(&other_kind), Err(OAuthError::InvalidRequest));
    let twice = exchange(&[("subject_token", "another")]);
    assert_eq!(subject_token(&twice), Err(OAuthError::InvalidRequest));
}

#[test]
fn an_exchange_names_its_grant_and_an_id_token() {
    let grant = form(&[
        ("grant_type", "authorization_code"),
        ("subject_token", "t"),
        ("subject_token_type", ID_TOKEN_TYPE),
    ]);
    assert_eq!(subject_token(&grant), Err(OAuthError::UnsupportedGrantType));
    let no_grant = form(&[
        ("subject_token", "t"),
        ("subject_token_type", ID_TOKEN_TYPE),
    ]);
    assert_eq!(subject_token(&no_grant), Err(OAuthError::InvalidRequest));
    let access = form(&[
        ("grant_type", GRANT_TYPE),
        ("subject_token", "t"),
        ("subject_token_type", ACCESS_TOKEN_TYPE),
    ]);
    assert_eq!(subject_token(&access), Err(OAuthError::InvalidRequest));
    let empty = form(&[
        ("grant_type", GRANT_TYPE),
        ("subject_token", ""),
        ("subject_token_type", ID_TOKEN_TYPE),
    ]);
    assert_eq!(subject_token(&empty), Err(OAuthError::InvalidRequest));
}

#[test]
fn a_revocation_names_one_token_and_at_most_its_kind() {
    assert_eq!(revoked_token(&form(&[("token", "t")])), Ok("t"));
    let hinted = form(&[("token", "t"), ("token_type_hint", "access_token")]);
    assert_eq!(revoked_token(&hinted), Ok("t"));
    for refused in [
        form(&[]),
        form(&[("token", "")]),
        form(&[("token", "t"), ("token", "u")]),
        form(&[("token", "t"), ("client_id", "notes-web")]),
    ] {
        assert_eq!(revoked_token(&refused), Err(OAuthError::InvalidRequest));
    }
}

fn basic(pair: &str) -> String {
    format!("Basic {}", STANDARD.encode(pair))
}

#[test]
fn an_app_authenticates_with_its_form_encoded_id_and_secret_in_http_basic() {
    let app = AppCredentials::from_basic(&basic("notes%3Aweb:s3cr%2Bt+x")).unwrap();
    assert_eq!(
        (app.client_id.as_str(), app.secret.as_str()),
        ("notes:web", "s3cr+t x")
    );
    let lower = AppCredentials::from_basic(&basic("notes-web:secret").replace("Basic", "basic"));
    assert!(lower.is_some());
    for refused in [
        basic("notes-web"),
        basic(":secret"),
        basic("notes-web:"),
        basic("notes-web:%zz"),
        format!("Bearer {}", STANDARD.encode("notes-web:secret")),
        "Basic not base64!".to_owned(),
    ] {
        assert!(AppCredentials::from_basic(&refused).is_none(), "{refused}");
    }
}

fn claims() -> ProviderClaims {
    ProviderClaims {
        issuer: "https://accounts.acme.example".to_owned(),
        subject: "248289761001".to_owned(),
        audience: vec!["notes-web".to_owned()],
        authorized_party: None,
        expires: 2000,
        not_before: None,
        issued: 1000,
    }
}

#[test]
fn a_provider_token_is_traded_only_through_the_app_it_was_made_for() {
    assert!(claims().tradable("notes-web", 1500));
    assert!(!claims().tradable("other-app", 1500));
    let several = ProviderClaims {
        audience: vec!["notes-web".to_owned(), "other-app".to_owned()],
        ..claims()
    };
    assert!(!several.tradable("notes-web", 1500));
    let named = ProviderClaims {
        authorized_party: Some("notes-web".to_owned()),
        ..several.clone()
    };
    assert!(named.tradable("notes-web", 1500));
    let for_another = ProviderClaims {
        authorized_party: Some("other-app".to_owned()),
        ..several
    };
    assert!(!for_another.tradable("notes-web", 1500));
    assert!(for_another.tradable("other-app", 1500));
    let party_outside = ProviderClaims {
        authorized_party: Some("notes-web".to_owned()),
        audience: vec!["other-app".to_owned()],
        ..claims()
    };
    assert!(!party_outside.tradable("notes-web", 1500));
}

#[test]
fn a_provider_token_is_current_by_the_databases_clock_give_or_take_a_minute() {
    assert!(claims().tradable("notes-web", 2059));
    assert!(!claims().tradable("notes-web", 2060));
    let ahead = ProviderClaims {
        issued: 1060,
        not_before: Some(1060),
        ..claims()
    };
    assert!(ahead.tradable("notes-web", 1000));
    assert!(!ahead.tradable("notes-web", 999));
    let long = ProviderClaims {
        subject: "s".repeat(SUBJECT_MAX_CHARS + 1),
        ..claims()
    };
    assert!(!long.tradable("notes-web", 1500));
}

#[test]
fn a_token_issued_in_the_second_of_a_sign_out_or_before_counts_for_nothing() {
    assert!(after_sign_out(1000, None));
    assert!(after_sign_out(1001, Some(1000)));
    assert!(!after_sign_out(1000, Some(1000)));
    assert!(!after_sign_out(999, Some(1000)));
    assert_eq!(first_second(None, 900), 900);
    assert_eq!(first_second(Some(1000), 900), 1001);
    assert_eq!(first_second(Some(1000), 1200), 1200);
}

#[test]
fn a_platform_token_lasts_its_lifetime_and_never_past_the_providers() {
    let quarter = TokenLifetime::default();
    assert_eq!(quarter.seconds(), 900);
    assert_eq!(expiry(1000, quarter, 5000), Some(1900));
    assert_eq!(expiry(1000, quarter, 1300), Some(1300));
    assert_eq!(expiry(1000, quarter, 1000), None);
    assert_eq!(TokenLifetime::new(0), None);
    assert_eq!(TokenLifetime::new(3601), None);
    assert_eq!(
        TokenLifetime::new(3600).map(TokenLifetime::seconds),
        Some(3600)
    );
}

#[test]
fn a_platform_token_lasting_longer_than_the_platforms_lifetime_does_not_last_at_most_it() {
    let lifetime = |seconds| TokenLifetime::new(seconds).unwrap();
    assert!(platform_claims().lasts_at_most(lifetime(900)));
    assert!(!platform_claims().lasts_at_most(lifetime(899)));
}

fn platform_claims() -> PlatformClaims {
    PlatformClaims {
        issuer: "https://xor.acme.example".to_owned(),
        audience: audience(
            "https://xor.acme.example",
            "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
        ),
        subject: "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f".to_owned(),
        client_id: "notes-web".to_owned(),
        id: "7c1e2d3f-4a5b-4c6d-8e7f-9a0b1c2d3e4f".to_owned(),
        issued: 1000,
        expires: 1900,
        auth_time: None,
    }
}

#[test]
fn a_platform_token_counts_until_it_expires_its_person_signs_out_or_its_app_is_added_again() {
    let standing = Standing {
        now: 1500,
        signed_out: None,
        added: 900,
    };
    assert_eq!(platform_claims().counts(standing), Some(400));
    let expired = Standing {
        now: 1900,
        ..standing
    };
    assert_eq!(platform_claims().counts(expired), None);
    let signed_out = Standing {
        signed_out: Some(1000),
        ..standing
    };
    assert_eq!(platform_claims().counts(signed_out), None);
    let added_again = Standing {
        added: 1001,
        ..standing
    };
    assert_eq!(platform_claims().counts(added_again), None);
    let added_then = Standing {
        added: 1000,
        ..standing
    };
    assert_eq!(platform_claims().counts(added_then), Some(400));
    assert_eq!(
        platform_claims().audience,
        "https://xor.acme.example/v1/projects/0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01"
    );
}

#[test]
fn each_refusal_has_its_oauth_name() {
    let names = [
        OAuthError::InvalidRequest,
        OAuthError::UnsupportedGrantType,
        OAuthError::InvalidGrant,
        OAuthError::InvalidClient,
    ]
    .map(OAuthError::as_str);
    assert_eq!(
        names,
        [
            "invalid_request",
            "unsupported_grant_type",
            "invalid_grant",
            "invalid_client"
        ]
    );
}
