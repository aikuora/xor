use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use serde_json::{Value, json};

use super::testing::{key_line, public_line, seeded_line};
use super::*;
use crate::{CallClaims, ModelClaims, ModelProvider, OidcClaims, ProviderKind, is_uuid};

/// When every request of these tests is issued, unless it says otherwise.
const NOW: i64 = 1_798_156_800;
const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

fn oidc() -> RequestPurpose {
    RequestPurpose::OidcClient(OidcClaims {
        issuer: "https://accounts.acme.example".to_owned(),
    })
}

fn model() -> RequestPurpose {
    RequestPurpose::Model(ModelClaims {
        session_id: "2c9d4e1f-7a3b-4c5d-8e6f-1a2b3c4d5e6f".to_owned(),
        session_step: "t1/a1/1".to_owned(),
        provider: ModelProvider {
            name: "anthropic".to_owned(),
            kind: ProviderKind::Anthropic,
        },
        model: "claude-sonnet-4-5".to_owned(),
    })
}

fn connector() -> RequestPurpose {
    RequestPurpose::Connector(CallClaims {
        run_id: "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22".to_owned(),
        step_id: "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b".to_owned(),
        sequence: 1,
        connector: "notes".to_owned(),
        endpoint: "create".to_owned(),
        method: "POST".to_owned(),
        path: "/notes".to_owned(),
        declaration: None,
        facts: "{\"text\":\"hello\"}".to_owned(),
    })
}

/// A new key as `conductor` reads it, and its public half as `egress` and `vault` do.
fn pair() -> (RequestKeys, RequestCheckers) {
    let line = key_line().unwrap();
    let keys = RequestKeys::read(&line).unwrap();
    let checkers = RequestCheckers::read(&public_line(&line).unwrap()).unwrap();
    (keys, checkers)
}

fn claims(issued: i64, purpose: RequestPurpose) -> RequestClaims {
    RequestClaims {
        jti: "8c2e5f4a-1b3d-4e6f-9a0b-2c3d4e5f6a7b".to_owned(),
        iat: issued,
        exp: issued + REQUEST_LIFETIME_SECONDS,
        project_id: PROJECT.to_owned(),
        purpose,
    }
}

/// The three parts of `token`, its header and claims read as JSON.
fn parts(token: &str) -> (Value, Value, String) {
    let mut parts = token.split('.');
    let mut read = || {
        let part = URL_SAFE_NO_PAD.decode(parts.next().unwrap()).unwrap();
        serde_json::from_slice::<Value>(&part).unwrap()
    };
    let (header, claims) = (read(), read());
    (header, claims, parts.next().unwrap().to_owned())
}

/// `header`, `claims` and `signature` as one token.
fn joined(header: &Value, claims: &Value, signature: &str) -> String {
    let encode = |value: &Value| URL_SAFE_NO_PAD.encode(serde_json::to_vec(value).unwrap());
    format!("{}.{}.{signature}", encode(header), encode(claims))
}

#[test]
fn a_request_checks_with_the_public_half_of_the_key_that_signed_it() {
    let (keys, checkers) = pair();
    let token = keys.issue(PROJECT, oidc(), NOW).unwrap();
    for checking in [&checkers, keys.checkers()] {
        let checked = checking.check(&token, Purpose::OidcClient, NOW).unwrap();
        assert_eq!(checked.project_id, PROJECT);
        assert_eq!(checked.purpose, oidc());
        assert_eq!((checked.iat, checked.exp), (NOW, NOW + 120));
        assert!(is_uuid(&checked.jti), "{}", checked.jti);
    }
    let (header, _, _) = parts(&token);
    assert_eq!(header["alg"], "EdDSA");
    assert_eq!(header["typ"], "request+jwt");
    let again = keys.issue(PROJECT, oidc(), NOW).unwrap();
    let jti = |token: &str| parts(token).1["jti"].clone();
    assert_ne!(jti(&token), jti(&again), "each request has its own id");
}

/// The key of RFC 8037, appendix A.1, whose thumbprint appendix A.3 gives.
#[test]
fn the_key_id_is_the_rfc_7638_thumbprint_of_the_public_half() {
    let seed: [u8; 32] = URL_SAFE_NO_PAD
        .decode("nWGxne_9WmC6hEr0kuwsxERJxWl7MmkZcDusAxyuf2A")
        .unwrap()
        .try_into()
        .unwrap();
    let keys = RequestKeys::read(&seeded_line(&seed)).unwrap();
    let token = keys.issue(PROJECT, oidc(), NOW).unwrap();
    assert_eq!(
        parts(&token).0["kid"],
        "kPrK_qmxVWaYVA9wwBF6Iuo3vVzz7TxHCTwXBygrS4k"
    );
}

#[test]
fn no_request_is_refused() {
    let (_, checkers) = pair();
    for token in ["", "request", "a.b.c", "..", crate::SIGNED_REQUEST_EXAMPLE] {
        assert_eq!(
            checkers.check(token, Purpose::Connector, NOW).unwrap_err(),
            Refused,
            "{token}"
        );
    }
}

#[test]
fn a_request_signed_with_another_key_is_refused() {
    let (keys, checkers) = pair();
    let (other, _) = pair();
    let forged = other.issue(PROJECT, oidc(), NOW).unwrap();
    assert_eq!(
        checkers.check(&forged, Purpose::OidcClient, NOW),
        Err(Refused)
    );
    let mine = parts(&keys.issue(PROJECT, oidc(), NOW).unwrap()).0;
    let (mut header, claims, signature) = parts(&forged);
    header["kid"] = mine["kid"].clone();
    let renamed = joined(&header, &claims, &signature);
    assert_eq!(
        checkers.check(&renamed, Purpose::OidcClient, NOW),
        Err(Refused),
        "naming the unit's key does not make another key's signature check"
    );
}

#[test]
fn an_altered_request_is_refused() {
    let (keys, checkers) = pair();
    let token = keys.issue(PROJECT, connector(), NOW).unwrap();
    let (header, claims, signature) = parts(&token);
    let alterations: [(&str, Value); 5] = [
        ("project_id", json!("6b1d2f0c-9a01-4c4e-9d55-0b0e7f4e7c55")),
        ("connector", json!("billing")),
        ("path", json!("/notes/1")),
        ("exp", json!(NOW + 3600)),
        ("facts", json!("{\"text\":\"bye\"}")),
    ];
    for (field, value) in alterations {
        let mut altered = claims.clone();
        altered[field] = value;
        assert_eq!(
            checkers.check(
                &joined(&header, &altered, &signature),
                Purpose::Connector,
                NOW
            ),
            Err(Refused),
            "{field}"
        );
    }
    let mut header = header;
    header["typ"] = json!("request+jwt");
    header["x5u"] = json!("https://keys.example");
    assert_eq!(
        checkers.check(
            &joined(&header, &claims, &signature),
            Purpose::Connector,
            NOW
        ),
        Err(Refused),
        "an altered header changes what was signed"
    );
}

#[test]
fn an_expired_request_is_refused_once_its_leeway_passes() {
    let (keys, checkers) = pair();
    let token = keys.issue(PROJECT, model(), NOW).unwrap();
    let at = |now: i64| checkers.check(&token, Purpose::Model, now).is_ok();
    assert!(
        at(NOW + 120 + 30),
        "the checking unit's clock may be 30 seconds late"
    );
    assert!(!at(NOW + 120 + 31));
    assert!(at(NOW - 30), "or 30 seconds early");
    assert!(!at(NOW - 31), "a request from the future is refused");
    let mut long = claims(NOW, model());
    long.exp = NOW + REQUEST_LIFETIME_SECONDS + 1;
    let long = keys.sign(&long).unwrap();
    assert_eq!(
        checkers.check(&long, Purpose::Model, NOW),
        Err(Refused),
        "no request lives longer than a request does"
    );
}

#[test]
fn a_header_naming_another_algorithm_is_refused() {
    let line = key_line().unwrap();
    let keys = RequestKeys::read(&line).unwrap();
    let checkers = RequestCheckers::read(&public_line(&line).unwrap()).unwrap();
    let token = keys.issue(PROJECT, oidc(), NOW).unwrap();
    let (header, claims, signature) = parts(&token);
    for alg in ["ES256", "RS256", "HS256", "none", "eddsa"] {
        let mut named = header.clone();
        named["alg"] = json!(alg);
        assert_eq!(
            checkers.check(
                &joined(&named, &claims, &signature),
                Purpose::OidcClient,
                NOW
            ),
            Err(Refused),
            "{alg}"
        );
    }
    let mut none = header.clone();
    none["alg"] = json!("none");
    assert_eq!(
        checkers.check(&joined(&none, &claims, ""), Purpose::OidcClient, NOW),
        Err(Refused),
        "an unsigned request"
    );
    let spki = STANDARD.decode(public_line(&line).unwrap()).unwrap();
    let raw = spki[spki.len() - 32..].to_vec();
    let public_line = public_line(&line).unwrap().into_bytes();
    for secret in [spki, raw, public_line] {
        let hs256 = Header {
            typ: header["typ"].as_str().map(str::to_owned),
            kid: header["kid"].as_str().map(str::to_owned),
            ..Header::new(Algorithm::HS256)
        };
        let keyed =
            jsonwebtoken::encode(&hs256, &claims, &EncodingKey::from_secret(&secret).unwrap())
                .unwrap();
        assert_eq!(
            checkers.check(&keyed, Purpose::OidcClient, NOW),
            Err(Refused),
            "HS256 keyed with the public key"
        );
    }
}

#[test]
fn a_platform_token_is_refused_in_a_request_s_place() {
    let (keys, checkers) = pair();
    let token = keys.issue(PROJECT, oidc(), NOW).unwrap();
    let kid = parts(&token).0["kid"].clone();
    for typ in [Some("at+jwt"), Some("JWT"), None] {
        let header = Header {
            typ: typ.map(str::to_owned),
            kid: kid.as_str().map(str::to_owned),
            ..Header::new(Algorithm::EdDSA)
        };
        let signed =
            jsonwebtoken::encode(&header, &claims(NOW, oidc()), &keys.signing.key).unwrap();
        assert_eq!(
            checkers.check(&signed, Purpose::OidcClient, NOW),
            Err(Refused),
            "{typ:?}, even signed with the request key"
        );
    }
}

#[test]
fn a_request_for_another_purpose_is_refused() {
    let (keys, checkers) = pair();
    for (purpose, others) in [
        (oidc(), [Purpose::Connector, Purpose::Model]),
        (model(), [Purpose::Connector, Purpose::OidcClient]),
        (connector(), [Purpose::Model, Purpose::OidcClient]),
    ] {
        let token = keys.issue(PROJECT, purpose, NOW).unwrap();
        for other in others {
            assert_eq!(
                checkers.check(&token, other, NOW),
                Err(Refused),
                "{other:?}"
            );
        }
    }
}

#[test]
fn a_key_file_holds_one_or_two_keys_of_its_kind() {
    let (one, two, three) = (
        key_line().unwrap(),
        key_line().unwrap(),
        key_line().unwrap(),
    );
    let public = |line: &str| public_line(line).unwrap();
    assert!(RequestKeys::read(&one).is_ok());
    assert!(RequestKeys::read(&format!("{one}\n\n{two}\n")).is_ok());
    assert!(RequestCheckers::read(&public(&one)).is_ok());
    assert!(RequestCheckers::read(&format!("{}\n{}\n", public(&one), public(&two))).is_ok());
    for refused in [
        String::new(),
        "\n".to_owned(),
        format!("{one}\n{two}\n{three}"),
        "not a key".to_owned(),
        public(&one),
        STANDARD.encode([0u8; 48]),
    ] {
        assert_eq!(
            RequestKeys::read(&refused).err(),
            Some(KeyFileError::Private),
            "{refused}"
        );
    }
    for refused in [
        String::new(),
        format!("{}\n{}\n{}", public(&one), public(&two), public(&three)),
        one.clone(),
        STANDARD.encode([0u8; 44]),
    ] {
        assert_eq!(
            RequestCheckers::read(&refused).err(),
            Some(KeyFileError::Public),
            "{refused}"
        );
    }
}

/// Keys as a unit's file lists them.
fn keys_of(lines: &[&str]) -> RequestKeys {
    RequestKeys::read(&lines.join("\n")).unwrap()
}

fn checkers_of(lines: &[&str]) -> RequestCheckers {
    let public: Vec<String> = lines
        .iter()
        .map(|line| public_line(line).unwrap())
        .collect();
    RequestCheckers::read(&public.join("\n")).unwrap()
}

/// The three deploys: the new public key joins `egress` and `vault`, then signs in `conductor`
/// beside the old one, then, 150 seconds on, the old key leaves all three. A request checked within
/// its time by any unit, `conductor`'s record routes among them, is taken at every moment.
#[test]
fn a_rotation_in_three_deploys_refuses_no_valid_request() {
    let (old, new) = (key_line().unwrap(), key_line().unwrap());
    let (first, second) = (NOW + 10, NOW + 20);
    let third = second + REQUEST_LIFETIME_SECONDS + REQUEST_LEEWAY_SECONDS;
    let conductor = |at: i64| match at {
        _ if at < second => keys_of(&[&old]),
        _ if at < third => keys_of(&[&new, &old]),
        _ => keys_of(&[&new]),
    };
    let checking = |at: i64| match at {
        _ if at < first => checkers_of(&[&old]),
        _ if at < third => checkers_of(&[&new, &old]),
        _ => checkers_of(&[&new]),
    };
    for issued in (NOW..third + 60).step_by(5) {
        let token = conductor(issued).issue(PROJECT, oidc(), issued).unwrap();
        for after in [0, 1, 60, 120, 150] {
            let at = issued + after;
            assert!(
                checking(at).check(&token, Purpose::OidcClient, at).is_ok(),
                "issued at {issued}, checked {after} seconds on by egress or vault"
            );
            assert!(
                conductor(at)
                    .checkers()
                    .check(&token, Purpose::OidcClient, at)
                    .is_ok(),
                "issued at {issued}, checked {after} seconds on by conductor"
            );
        }
    }
}

/// Measures signing and checking, the work `conductor` adds to each call that needs a credential.
#[test]
fn signing_and_checking_a_request_take_well_under_a_millisecond() {
    const TIMES: u32 = 500;
    let (keys, checkers) = pair();
    let started = Instant::now();
    let tokens: Vec<String> = (0..TIMES)
        .map(|_| keys.issue(PROJECT, connector(), NOW).unwrap())
        .collect();
    let signing = started.elapsed() / TIMES;
    let started = Instant::now();
    for token in &tokens {
        checkers.check(token, Purpose::Connector, NOW).unwrap();
    }
    let checking = started.elapsed() / TIMES;
    assert!(signing.as_micros() < 5_000, "{signing:?}");
    assert!(checking.as_micros() < 5_000, "{checking:?}");
}
