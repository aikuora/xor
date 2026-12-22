use protocol::{ProviderKind, Purpose};
use serde_json::{Value, json};

use super::*;

const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
const TICKET: &str = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b";
/// The id of the key the example is sealed for.
const KEY_ID: &str = "00000000-0000-4000-8000-000000000001";

fn sealed() -> Value {
    json!({
        "format": 1,
        "key": KEY_ID.to_ascii_uppercase(),
        "ticket": TICKET,
        "enc": "ZIScMTQ3ByCSFmZU51a5DQMpelsVPXzP9nAVK3zW6ts",
        "ciphertext": "36_qrdYi1t-s3hkVQmXJw8WBR5e28Ac4KcVDkkk-Mlzmug"
    })
}

fn with(part: &str, value: Value) -> Vec<u8> {
    let mut sealed = sealed();
    sealed[part] = value;
    sealed.to_string().into_bytes()
}

#[test]
fn a_sealed_credential_of_the_format_is_read_with_its_bytes_decoded() {
    let envelope = read(sealed().to_string().as_bytes()).unwrap();
    assert_eq!(envelope.key, KEY_ID);
    assert_eq!(envelope.ticket, TICKET);
    assert_eq!(envelope.enc.len(), 32);
    assert_eq!(envelope.ciphertext.len(), 34);
}

#[test]
fn a_body_over_the_limit_is_refused_before_it_is_read() {
    let mut body = sealed().to_string().into_bytes();
    body.resize(SEALED_MAX_BYTES + 1, b' ');
    assert_eq!(read(&body), Err(NotSealed::TooLarge));
    body.truncate(SEALED_MAX_BYTES);
    assert!(read(&body).is_ok());
}

#[test]
fn anything_but_one_sealed_credential_is_not_the_format() {
    let several = json!([sealed(), sealed()]).to_string();
    let mut surprise = sealed();
    surprise["secret"] = "a-key".into();
    let surprise = surprise.to_string();
    for body in [
        "a-key",
        "\"a-key\"",
        r#"{"secret": "a-key"}"#,
        several.as_str(),
        surprise.as_str(),
        "{}",
    ] {
        assert_eq!(
            read(body.as_bytes()),
            Err(NotSealed::NotTheFormat),
            "{body}"
        );
    }
}

#[test]
fn each_part_that_is_not_what_the_format_says_is_named() {
    let short = URL_SAFE_NO_PAD.encode([1; 16]);
    let long_enc = URL_SAFE_NO_PAD.encode([1; 33]);
    for (body, part) in [
        (with("format", json!(2)), "format"),
        (with("key", json!("key-1")), "key"),
        (with("ticket", json!("ticket-1")), "ticket"),
        (with("enc", json!("not base64url!")), "enc"),
        (with("enc", json!(long_enc)), "enc"),
        (
            with("enc", json!("ZIScMTQ3ByCSFmZU51a5DQMpelsVPXzP9nAVK3zW6ts=")),
            "enc",
        ),
        (with("ciphertext", json!(short)), "ciphertext"),
        (with("ciphertext", json!("a+b/")), "ciphertext"),
    ] {
        assert_eq!(read(&body), Err(NotSealed::Invalid(part)), "{part}");
    }
}

#[test]
fn the_info_names_the_entry_and_the_ticket() {
    let envelope = read(sealed().to_string().as_bytes()).unwrap();
    let project = ProjectId::parse(PROJECT).unwrap();
    let entry = Entry::new(Purpose::Connector, "notes").unwrap();
    assert_eq!(
        String::from_utf8(envelope.info(&project, &entry)).unwrap(),
        format!(
            r#"{{"format":1,"name":"notes","project":"{PROJECT}","purpose":"connector","ticket":"{TICKET}"}}"#
        )
    );
}

#[test]
fn a_model_keys_info_names_its_providers_kind() {
    let envelope = read(&with("kind", json!("openai"))).unwrap();
    assert_eq!(envelope.kind, Some(ProviderKind::Openai));
    let project = ProjectId::parse(PROJECT).unwrap();
    let entry = Entry::new(Purpose::Model, "main").unwrap();
    assert_eq!(
        String::from_utf8(envelope.info(&project, &entry)).unwrap(),
        format!(
            r#"{{"format":1,"kind":"openai","name":"main","project":"{PROJECT}","purpose":"model","ticket":"{TICKET}"}}"#
        )
    );
}

#[test]
fn a_model_key_names_its_kind_and_no_other_credential_names_one() {
    let model = Entry::new(Purpose::Model, "main").unwrap();
    let connector = Entry::new(Purpose::Connector, "main").unwrap();
    let issuer = Entry::new(Purpose::OidcClient, "https://accounts.acme.example").unwrap();
    let kinded = read(&with("kind", json!("anthropic"))).unwrap();
    let kindless = read(sealed().to_string().as_bytes()).unwrap();
    assert_eq!(kinded.bound_to(&model), Ok(()));
    assert_eq!(kindless.bound_to(&connector), Ok(()));
    assert_eq!(kindless.bound_to(&issuer), Ok(()));
    assert_eq!(kindless.bound_to(&model), Err(NotSealed::Invalid("kind")));
    assert_eq!(kinded.bound_to(&connector), Err(NotSealed::Invalid("kind")));
    assert_eq!(kinded.bound_to(&issuer), Err(NotSealed::Invalid("kind")));
    assert_eq!(
        read(&with("kind", json!("azure"))),
        Err(NotSealed::NotTheFormat)
    );
}

#[test]
fn a_wanted_model_key_names_its_kind_and_fits_only_a_key_of_that_kind() {
    let model = || Entry::new(Purpose::Model, "main").unwrap();
    let connector = || Entry::new(Purpose::Connector, "main").unwrap();
    assert!(Wanted::new(model(), None).is_none());
    assert!(Wanted::new(connector(), Some(ProviderKind::Anthropic)).is_none());
    let anthropic = Wanted::new(model(), Some(ProviderKind::Anthropic)).unwrap();
    let kinded = |kind: &str| read(&with("kind", json!(kind))).unwrap();
    assert!(anthropic.fits(&kinded("anthropic")));
    assert!(!anthropic.fits(&kinded("openai")));
    assert!(!anthropic.fits(&read(sealed().to_string().as_bytes()).unwrap()));
    let wanted_connector = Wanted::new(connector(), None).unwrap();
    assert!(wanted_connector.fits(&read(sealed().to_string().as_bytes()).unwrap()));
    assert!(!wanted_connector.fits(&kinded("anthropic")));
}

#[test]
fn an_entry_is_named_plainly_and_within_an_issuers_length() {
    assert!(Entry::new(Purpose::OidcClient, "https://accounts.acme.example").is_some());
    // A local platform's provider, which only conductor decides whether to trust.
    assert!(Entry::new(Purpose::OidcClient, "http://localhost:5556/dex").is_some());
    let longest = "a".repeat(ISSUER_MAX_CHARS);
    assert!(Entry::new(Purpose::Connector, &longest).is_some());
    for name in [
        String::new(),
        "a".repeat(ISSUER_MAX_CHARS + 1),
        "two words".to_owned(),
        "notes\n".to_owned(),
        "notes\u{0}".to_owned(),
    ] {
        assert!(Entry::new(Purpose::Connector, &name).is_none(), "{name:?}");
    }
}

#[test]
fn a_credential_never_shows_itself() {
    let credential = Credential::new("a-key".to_owned()).unwrap();
    assert_eq!(format!("{credential:?}"), "Credential(hidden)");
    assert_eq!(credential.reveal(), "a-key");
    assert!(Credential::new(String::new()).is_none());
}

#[test]
fn opened_bytes_are_a_credential_only_when_they_are_text() {
    assert_eq!(
        Credential::opened(b"a-key".to_vec()).map(|found| found.reveal().to_owned()),
        Some("a-key".to_owned())
    );
    assert!(Credential::opened(Vec::new()).is_none());
    assert!(Credential::opened(vec![0xff, 0xfe]).is_none());
}
