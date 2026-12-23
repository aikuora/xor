use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use serde_json::{Value, json};

use super::testing::{ProviderKey, key_line, keys};
use super::*;

const ISSUER: &str = "https://xor.acme.example";
const AUDIENCE: &str = "https://xor.acme.example/v1/projects/0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

/// RFC 8037's example Ed25519 key, appendix A.1, whose thumbprint appendix A.3 gives.
const RFC_8037_D: &str = "nWGxne_9WmC6hEr0kuwsxERJxWl7MmkZcDusAxyuf2A";
const RFC_8037_X: &str = "11qYAYKxCrfVS_7TyWQHOg7hcvPapiMlrwIaaPcHURo";
const RFC_8037_KID: &str = "kPrK_qmxVWaYVA9wwBF6Iuo3vVzz7TxHCTwXBygrS4k";

fn claims() -> PlatformClaims {
    PlatformClaims {
        issuer: ISSUER.to_owned(),
        audience: AUDIENCE.to_owned(),
        subject: "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f".to_owned(),
        client_id: "notes-web".to_owned(),
        id: "7c1e2d3f-4a5b-4c6d-8e7f-9a0b1c2d3e4f".to_owned(),
        issued: 1000,
        expires: 1900,
        auth_time: None,
    }
}

fn encoded(value: &Value) -> String {
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(value).unwrap())
}

/// `token`'s part `index` read as JSON.
fn part(token: &str, index: usize) -> Value {
    let part = token.split('.').nth(index).unwrap();
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap()
}

#[test]
fn a_key_is_named_by_its_rfc_7638_thumbprint_and_published_as_a_jwk() {
    let mut der = vec![
        0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04,
        0x20,
    ];
    der.extend(URL_SAFE_NO_PAD.decode(RFC_8037_D).unwrap());
    let kept = keys(&[&STANDARD.encode(der)]);
    assert_eq!(
        kept.published(),
        json!({"keys": [{
            "kty": "OKP", "crv": "Ed25519", "x": RFC_8037_X,
            "alg": "EdDSA", "use": "sig", "kid": RFC_8037_KID
        }]})
    );
}

#[test]
fn the_key_file_holds_one_or_two_ed25519_keys_in_pkcs8() {
    let (first, second) = (key_line(), key_line());
    assert_eq!(
        keys(&[&first]).published()["keys"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let both = keys(&[&first, "", &second]);
    assert_eq!(both.published()["keys"].as_array().unwrap().len(), 2);
    let three = [first.as_str(), &second, &key_line()].join("\n");
    let not_a_key = STANDARD.encode([0_u8; 48]);
    let short = STANDARD.encode(&STANDARD.decode(&first).unwrap()[..40]);
    for refused in ["", "\n\n", &three, "not base64", &not_a_key, &short] {
        assert!(TokenKeys::read(refused).is_err(), "{refused}");
    }
}

#[test]
fn a_platform_token_is_an_eddsa_at_jwt_its_first_key_signs_and_each_key_checks() {
    let (first, second) = (key_line(), key_line());
    let rotating = keys(&[&first, &second]);
    let token = rotating.sign(&claims()).unwrap();
    let header = part(&token, 0);
    assert_eq!(
        (&header["alg"], &header["typ"]),
        (&json!("EdDSA"), &json!("at+jwt"))
    );
    assert_eq!(header["kid"], rotating.published()["keys"][0]["kid"]);
    assert_eq!(
        part(&token, 1),
        json!({
            "iss": ISSUER, "aud": AUDIENCE, "sub": claims().subject, "client_id": "notes-web",
            "jti": claims().id, "iat": 1000, "exp": 1900
        })
    );
    assert_eq!(rotating.check(&token, (ISSUER, AUDIENCE)), Some(claims()));
    let moved = keys(&[&second, &first]);
    assert_eq!(moved.check(&token, (ISSUER, AUDIENCE)), Some(claims()));
    let retired = keys(&[&second]);
    assert_eq!(retired.check(&token, (ISSUER, AUDIENCE)), None);
}

#[test]
fn a_platform_token_of_another_issuer_or_project_is_refused() {
    let kept = keys(&[&key_line()]);
    let token = kept.sign(&claims()).unwrap();
    assert_eq!(
        kept.check(&token, ("https://other.example", AUDIENCE)),
        None
    );
    let other = "https://xor.acme.example/v1/projects/7a1c3e5f-0000-4000-8000-0000000000ff";
    assert_eq!(kept.check(&token, (ISSUER, other)), None);
}

#[test]
fn an_altered_platform_token_is_refused() {
    let kept = keys(&[&key_line()]);
    let token = kept.sign(&claims()).unwrap();
    let parts: Vec<&str> = token.split('.').collect();
    let mut claims_part = part(&token, 1);
    claims_part["sub"] = json!("2c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f");
    let other_claims = format!("{}.{}.{}", parts[0], encoded(&claims_part), parts[2]);
    let mut header = part(&token, 0);
    header["typ"] = json!("JWT");
    let other_header = format!("{}.{}.{}", encoded(&header), parts[1], parts[2]);
    let other_signature = format!("{}.{}.{}", parts[0], parts[1], encoded(&json!("x")));
    for altered in [other_claims, other_header, other_signature] {
        assert_eq!(kept.check(&altered, (ISSUER, AUDIENCE)), None, "{altered}");
    }
}

#[test]
fn a_platform_token_without_its_type_or_with_alg_none_is_refused() {
    let kept = keys(&[&key_line()]);
    let kid = kept.published()["keys"][0]["kid"].clone();
    let body = encoded(&part(&kept.sign(&claims()).unwrap(), 1));
    let none = encoded(&json!({"alg": "none", "typ": "at+jwt", "kid": kid}));
    assert_eq!(
        kept.check(&format!("{none}.{body}."), (ISSUER, AUDIENCE)),
        None
    );
    let untyped = encoded(&json!({"alg": "EdDSA", "kid": kid}));
    let signed = kept.sign(&claims()).unwrap();
    let signature = signed.rsplit('.').next().unwrap();
    let token = format!("{untyped}.{body}.{signature}");
    assert_eq!(kept.check(&token, (ISSUER, AUDIENCE)), None);
}

#[test]
fn a_providers_id_token_is_not_a_platform_token_nor_the_other_way_round() {
    let provider = ProviderKey::new("2026-12-key");
    let id_token = provider.sign(&json!({
        "iss": ISSUER, "aud": AUDIENCE, "sub": "248289761001", "iat": 1000, "exp": 1900
    }));
    let kept = keys(&[&key_line()]);
    assert_eq!(kept.check(&id_token, (ISSUER, AUDIENCE)), None);
    let platform = kept.sign(&claims()).unwrap();
    assert_eq!(ProviderTokens.key_id(&platform), None);
    let set = json!({"keys": [provider.public.clone(), kept.published()["keys"][0].clone()]});
    let set = set.as_object().unwrap();
    assert_eq!(
        ProviderTokens.verify(&platform, set, (ISSUER, "notes-web")),
        None
    );
}

#[test]
fn a_providers_id_token_is_read_with_rs256_and_the_key_its_kid_names() {
    let provider = ProviderKey::new("2026-12-key");
    let other = ProviderKey::new("2026-11-key");
    let token = provider.sign(&json!({
        "iss": "https://accounts.acme.example", "aud": ["notes-web", "other"], "azp": "notes-web",
        "sub": "248289761001", "iat": 1000, "exp": 1900, "nbf": 990,
        "email_verified": "true", "is_private_email": "false"
    }));
    let set = json!({"keys": [
        {"kty": "EC", "kid": "ec", "crv": "P-256"}, other.public.clone(), provider.public.clone()
    ]});
    let set = set.as_object().unwrap();
    let expected = ("https://accounts.acme.example", "notes-web");
    let read = ProviderTokens.verify(&token, set, expected).unwrap();
    assert_eq!(read.audience, ["notes-web", "other"]);
    assert_eq!(
        (
            read.authorized_party.as_deref(),
            read.not_before,
            read.issued
        ),
        (Some("notes-web"), Some(990), 1000)
    );
    let wrong = ("https://accounts.acme.example", "another-app");
    assert!(ProviderTokens.verify(&token, set, wrong).is_none());
    let elsewhere = ("https://login.acme.example", "notes-web");
    assert!(ProviderTokens.verify(&token, set, elsewhere).is_none());
    let without = json!({"keys": [other.public]});
    assert!(
        ProviderTokens
            .verify(&token, without.as_object().unwrap(), expected)
            .is_none()
    );
}
