//! Attacks on the OIDC routes, each through egress's served API against fake providers on
//! 127.0.0.1: forcing key-set fetches with unknown key ids, a key the provider removed kept in use,
//! a discovery document that points elsewhere or names another issuer, a key-set address that
//! reaches another host or another origin than the one configured for it, a code sent to a
//! provider believed only for its key set, and making the client secret leave egress.

use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::outbound::{
    FakeClock, GOOGLE, GOOGLE_CERTS, ISSUER, NO_SECRET, PROJECT, PROVIDER, SECRET, TOKEN, document,
    egress, exchange, google, google_document, key_set, ok, one, paths, provider, vault,
};

/// Asks for the provider `issuer` with a key id its key set lacks.
fn unknown_key(issuer: &str) -> Value {
    json!({"issuer": issuer, "kid": "rotated-or-forged"})
}

#[tokio::test]
async fn a_token_naming_an_unknown_key_fetches_the_key_set_at_most_once_a_minute_per_issuer() {
    let other = "https://login.other.example";
    let (first_base, first) = provider(document(ISSUER), ok()).await;
    let (second_base, second) = provider(document(other), ok()).await;
    let clock = FakeClock::default();
    let bases = [(ISSUER, first_base.as_str()), (other, second_base.as_str())];
    let egress = egress(&bases, &vault().await, &clock).await;
    let ask = async |issuer: &str, second: u64| {
        clock.set(second);
        let answer = egress
            .call(&PROVIDER, &[], Some(&unknown_key(issuer)))
            .await;
        assert_eq!(answer.unwrap().status, 200);
    };
    for second in [0, 1, 20, 59] {
        for _ in 0..5 {
            ask(ISSUER, second).await;
        }
    }
    ask(other, 59).await;
    assert_eq!((first.count("/keys"), second.count("/keys")), (1, 1));
    ask(ISSUER, 60).await;
    ask(ISSUER, 61).await;
    ask(other, 61).await;
    assert_eq!((first.count("/keys"), second.count("/keys")), (2, 1));
    ask(other, 119).await;
    assert_eq!((first.count("/keys"), second.count("/keys")), (2, 2));
}

#[tokio::test]
async fn a_key_the_provider_removed_is_answered_for_at_most_five_minutes() {
    let (base, fake) = provider(document(ISSUER), ok()).await;
    let clock = FakeClock::default();
    let egress = egress(&[(ISSUER, &base)], &vault().await, &clock).await;
    let answered = async |second: u64| {
        clock.set(second);
        let asked = json!({"issuer": ISSUER, "kid": "one"});
        let answer = egress.call(&PROVIDER, &[], Some(&asked)).await.unwrap();
        assert_eq!(answer.status, 200);
        answer.json::<Value>().unwrap()["key_set"].clone()
    };
    assert_eq!(answered(0).await, key_set("one"));
    *fake.keys.lock().unwrap() = key_set("two");
    assert_eq!(answered(299).await, key_set("one"));
    assert_eq!(answered(300).await, key_set("two"));
}

/// egress refuses each route, each asked first, for a provider publishing `published`, which names
/// an endpoint at another origin, and asks it neither its key set nor its token endpoint.
async fn refuses_everything_of(published: &Value) {
    for (operation, body) in [
        (&PROVIDER, json!({"issuer": ISSUER})),
        (&TOKEN, exchange(PROJECT)),
    ] {
        let (egress, fake) = one(published.clone(), ok()).await;
        let answer = egress.call(operation, &[], Some(&body)).await.unwrap();
        assert_eq!(answer.status, 502, "{published}");
        assert!(String::from_utf8_lossy(&answer.body).contains("another origin"));
        assert_eq!(fake.count("/keys") + fake.count("/token"), 0);
    }
}

#[tokio::test]
async fn a_discovery_document_naming_an_endpoint_at_another_origin_is_refused() {
    let (elsewhere, other_host) = provider(json!({}), ok()).await;
    for field in ["authorization_endpoint", "token_endpoint", "jwks_uri"] {
        for address in [
            format!("{elsewhere}/dex/{field}"),
            "http://accounts.acme.example/dex/keys".to_owned(),
            "https://accounts.acme.example:8443/dex/keys".to_owned(),
        ] {
            let mut published = document(ISSUER);
            published[field] = address.into();
            refuses_everything_of(&published).await;
        }
    }
    assert!(other_host.seen().is_empty());
}

#[tokio::test]
async fn a_discovery_document_naming_another_issuer_is_refused() {
    for issuer in [
        "https://evil.example/dex",
        "https://accounts.acme.example/dex/",
        "https://accounts.acme.example",
    ] {
        let (egress, fake) = one(document(issuer), ok()).await;
        let answer = egress
            .call(&PROVIDER, &[], Some(&json!({"issuer": ISSUER})))
            .await
            .unwrap();
        assert_eq!(answer.status, 502, "{issuer}");
        assert!(String::from_utf8_lossy(&answer.body).contains("another issuer"));
        assert_eq!(fake.count("/keys"), 0);
    }
}

#[tokio::test]
async fn a_key_set_address_at_another_host_is_never_fetched() {
    let (internal, internal_host) = provider(json!({}), ok()).await;
    let mut published = document(ISSUER);
    published["jwks_uri"] = format!("{internal}/latest/meta-data/keys").into();
    let (egress, _) = one(published, ok()).await;
    let answer = egress
        .call(&PROVIDER, &[], Some(&json!({"issuer": ISSUER})))
        .await
        .unwrap();
    assert_eq!(answer.status, 502);
    assert!(internal_host.seen().is_empty());
}

#[tokio::test]
async fn the_key_set_is_fetched_at_the_configured_base_even_when_the_issuer_names_another_host() {
    let (internal, internal_host) = provider(json!({}), ok()).await;
    let issuer = format!("{internal}/dex");
    let (base, fake) = provider(document(&issuer), ok()).await;
    let egress = egress(&[(&issuer, &base)], &vault().await, &FakeClock::default()).await;
    let answer = egress
        .call(&PROVIDER, &[], Some(&json!({"issuer": issuer})))
        .await
        .unwrap();
    assert_eq!(answer.status, 200);
    let provider: Value = answer.json().unwrap();
    assert_eq!(provider["authorization_endpoint"], format!("{issuer}/auth"));
    assert_eq!(fake.count("/dex/keys"), 1);
    assert!(internal_host.seen().is_empty());
}

#[tokio::test]
async fn a_key_set_at_another_origin_than_the_one_configured_for_its_issuer_is_refused() {
    let (elsewhere, other_host) = provider(json!({}), ok()).await;
    let jwks_uris: [fn(&str, &str) -> String; 4] = [
        |_, _| format!("{GOOGLE}{GOOGLE_CERTS}"),
        |elsewhere, _| format!("{elsewhere}{GOOGLE_CERTS}"),
        |_, keys| format!("{}{GOOGLE_CERTS}", keys.replacen("http:", "https:", 1)),
        |_, _| "http://169.254.169.254/latest/meta-data/keys".to_owned(),
    ];
    for jwks_uri in jwks_uris {
        let (egress, issuer, keys) = google(|keys| {
            let mut published = google_document(keys);
            published["jwks_uri"] = jwks_uri(&elsewhere, keys).into();
            published
        })
        .await;
        let asked = json!({"issuer": GOOGLE, "kid": "one"});
        let answer = egress.call(&PROVIDER, &[], Some(&asked)).await.unwrap();
        assert_eq!(answer.status, 502);
        assert!(String::from_utf8_lossy(&answer.body).contains("another origin"));
        assert_eq!(paths(&issuer), ["/.well-known/openid-configuration"]);
        assert!(keys.seen().is_empty());
    }
    assert!(other_host.seen().is_empty());
}

#[tokio::test]
async fn a_discovery_document_naming_another_issuer_than_a_key_set_providers_is_refused() {
    for other in [
        "accounts.google.com",
        "https://accounts.google.com/",
        "https://evil.example",
    ] {
        let (egress, _, keys) = google(|keys| {
            let mut published = google_document(keys);
            published["issuer"] = other.into();
            published
        })
        .await;
        let asked = json!({"issuer": GOOGLE});
        let answer = egress.call(&PROVIDER, &[], Some(&asked)).await.unwrap();
        assert_eq!(answer.status, 502, "{other}");
        assert!(String::from_utf8_lossy(&answer.body).contains("another issuer"));
        assert!(keys.seen().is_empty());
    }
}

#[tokio::test]
async fn a_code_is_never_exchanged_with_a_provider_believed_only_for_its_key_set() {
    let (egress, issuer, keys) = google(google_document).await;
    let mut asked = exchange(PROJECT);
    asked["issuer"] = GOOGLE.into();
    let answer = egress.call(&TOKEN, &[], Some(&asked)).await.unwrap();
    assert_eq!(answer.status, 502);
    assert!(String::from_utf8_lossy(&answer.body).contains("only for its key set"));
    assert_eq!(issuer.count("/token") + keys.count("/token"), 0);
}

/// Whether `body` holds the client secret raw, form-encoded or in base64.
fn holds_the_secret(body: &[u8]) -> bool {
    let body = String::from_utf8_lossy(body);
    let forms = [
        SECRET.to_owned(),
        "s3cr3t%2Fwith%2Bodd%26chars".to_owned(),
        STANDARD.encode(SECRET),
    ];
    forms.iter().any(|form| body.contains(form.as_str()))
}

#[tokio::test]
async fn the_client_secret_never_appears_in_an_answer_or_an_error() {
    let echo =
        json!({"error": "invalid_client", "error_description": format!("bad secret {SECRET}")});
    let answers = [
        ok(),
        (StatusCode::BAD_REQUEST, echo.clone()),
        (StatusCode::UNAUTHORIZED, echo.clone()),
        (StatusCode::INTERNAL_SERVER_ERROR, echo),
        (StatusCode::OK, json!({"access_token": SECRET})),
        (
            StatusCode::OK,
            json!({"note": "s3cr3t%2Fwith%2Bodd%26chars"}),
        ),
    ];
    for token in answers {
        let (egress, _) = one(document(ISSUER), token).await;
        for project in [PROJECT, NO_SECRET] {
            let answer = egress
                .call(&TOKEN, &[], Some(&exchange(project)))
                .await
                .unwrap();
            assert!(!holds_the_secret(&answer.body), "{}", answer.status);
        }
    }
}
