//! The ID token's checks: its signature, algorithm, issuer, audience, expiry, nonce and key. Each
//! refused token sends the browser back to the console with the reason, opens no session and makes
//! no person.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use openidconnect::PrivateSigningKey;
use openidconnect::core::{CoreHmacKey, CoreJwsSigningAlgorithm};
use serde_json::{Value, json};

use super::{Answer, CLIENT, ISSUER, Key, Platformed, encoded, platformed, session_cookie};

const SUBJECT: &str = "248289761001";

/// The callback's answer once the provider hands out what `token` makes of the claims of a sign-in
/// to redeem the project's invitation.
async fn returned(platform: &Platformed, token: impl FnOnce(Value) -> String) -> Answer {
    let started = platform.start(ISSUER, Some(&platform.invitation)).await;
    let claims = platform.claims(ISSUER, SUBJECT, &started.nonce).await;
    platform.hands_out(token(claims));
    platform
        .callback(Some(started.cookie), &started.state)
        .await
}

/// `key`'s signature of `claims`, one of its bits flipped.
pub fn badly_signed(key: &Key, claims: &Value) -> String {
    let token = key.sign(claims);
    let (signed, signature) = token.rsplit_once('.').unwrap();
    let mut bytes = URL_SAFE_NO_PAD.decode(signature).unwrap();
    bytes[0] ^= 1;
    format!("{signed}.{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// `claims` under `alg=none`, unsigned.
pub fn unsigned(claims: &Value) -> String {
    let header = json!({"alg": "none", "typ": "JWT"});
    format!("{}.{}.", encoded(&header), encoded(claims))
}

/// `claims` signed HS256 with `key`'s public half, which anyone has, as the shared secret.
pub fn signed_with_public_key(key: &Key, claims: &Value) -> String {
    let header = json!({"alg": "HS256", "typ": "JWT", "kid": key.kid});
    let signed = format!("{}.{}", encoded(&header), encoded(claims));
    let secret = CoreHmacKey::new(key.public.to_string().into_bytes());
    let signature = secret
        .sign(&CoreJwsSigningAlgorithm::HmacSha256, signed.as_bytes())
        .unwrap();
    format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature))
}

/// That `answer` refused the sign-in for the provider's token, and nothing came of it.
async fn refused(platform: &Platformed, answer: &Answer) {
    assert_eq!(answer.status, 303);
    assert_eq!(
        answer.location(),
        format!("/console/{}/?refused=provider", platform.project)
    );
    assert_eq!(session_cookie(answer), None);
    assert_eq!(platform.count("person").await, 0);
    assert_eq!(platform.count("project_admin").await, 0);
    assert_eq!(platform.count("console_session").await, 0);
}

#[tokio::test]
async fn a_correctly_signed_token_redeems_the_invitation_in_postgres() {
    let platform = platformed().await;
    let answer = returned(&platform, |claims| platform.key.sign(&claims)).await;
    assert_eq!(answer.location(), format!("/console/{}/", platform.project));
    assert!(session_cookie(&answer).is_some());
    assert_eq!(platform.count("person").await, 1);
    let provided = platform.egress.0.lock().unwrap();
    let exchange = &provided.exchanges[0];
    assert_eq!(exchange["client_id"], CLIENT);
    assert_eq!(exchange["issuer"], ISSUER);
    assert_eq!(exchange["project_id"], platform.project.as_str());
    assert_eq!(
        exchange["redirect_uri"],
        "https://xor.acme.example/v1/sign-in/callback"
    );
    assert!(exchange["verifier"].as_str().unwrap().len() >= 43);
}

#[tokio::test]
async fn a_token_with_a_bad_signature_is_refused_in_postgres() {
    let platform = platformed().await;
    let answer = returned(&platform, |claims| badly_signed(&platform.key, &claims)).await;
    refused(&platform, &answer).await;
}

#[tokio::test]
async fn a_token_with_alg_none_is_refused_in_postgres() {
    let platform = platformed().await;
    let answer = returned(&platform, |claims| unsigned(&claims)).await;
    refused(&platform, &answer).await;
}

#[tokio::test]
async fn a_token_signed_hs256_with_the_public_key_is_refused_in_postgres() {
    let platform = platformed().await;
    let answer = returned(&platform, |claims| {
        signed_with_public_key(&platform.key, &claims)
    })
    .await;
    refused(&platform, &answer).await;
}

#[tokio::test]
async fn a_token_from_an_untrusted_issuer_is_refused_in_postgres() {
    let platform = platformed().await;
    let answer = returned(&platform, |mut claims| {
        claims["iss"] = json!("https://accounts.evil.example");
        platform.key.sign(&claims)
    })
    .await;
    refused(&platform, &answer).await;
}

#[tokio::test]
async fn a_token_for_another_audience_is_refused_in_postgres() {
    let platform = platformed().await;
    let answer = returned(&platform, |mut claims| {
        claims["aud"] = json!("another-client");
        platform.key.sign(&claims)
    })
    .await;
    refused(&platform, &answer).await;
}

#[tokio::test]
async fn an_expired_token_is_refused_in_postgres() {
    let platform = platformed().await;
    let answer = returned(&platform, |mut claims| {
        let issued = claims["iat"].as_i64().unwrap();
        claims["iat"] = json!(issued - 7200);
        claims["exp"] = json!(issued - 3600);
        platform.key.sign(&claims)
    })
    .await;
    refused(&platform, &answer).await;
}

#[tokio::test]
async fn a_token_with_a_mismatched_nonce_is_refused_in_postgres() {
    let platform = platformed().await;
    let answer = returned(&platform, |mut claims| {
        claims["nonce"] = json!("a-nonce-of-another-sign-in");
        platform.key.sign(&claims)
    })
    .await;
    refused(&platform, &answer).await;
}

#[tokio::test]
async fn a_token_signed_with_a_rotated_out_key_is_refused_in_postgres() {
    let platform = platformed().await;
    // The provider rotated `old` out: neither its key set nor a second asking lists it.
    let old = Key::new("2025-01-key");
    let answer = returned(&platform, |claims| old.sign(&claims)).await;
    refused(&platform, &answer).await;
}

#[tokio::test]
async fn a_token_with_an_unknown_kid_is_refused_after_asking_again_in_postgres() {
    let platform = platformed().await;
    let unknown = Key::new("never-published");
    let answer = returned(&platform, |claims| unknown.sign(&claims)).await;
    refused(&platform, &answer).await;
    let asked = platform.egress.0.lock().unwrap().asked_kids.clone();
    assert!(
        asked.contains(&Some("never-published".to_owned())),
        "egress is asked again for the key: {asked:?}"
    );
}

#[tokio::test]
async fn a_key_rotated_in_is_found_by_asking_again_for_its_kid_in_postgres() {
    let platform = platformed().await;
    let new = Key::new("2027-01-key");
    platform.egress.0.lock().unwrap().rotated = vec![new.public.clone()];
    let answer = returned(&platform, |claims| new.sign(&claims)).await;
    assert_eq!(answer.location(), format!("/console/{}/", platform.project));
    assert!(session_cookie(&answer).is_some());
}
