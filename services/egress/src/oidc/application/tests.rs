use std::collections::BTreeMap;
use std::future::{Future, ready};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use serde_json::json;

use super::super::adapters::addresses::{Reach, address, providers};
use super::super::domain::{ClientSecret, Discovery, KeySet, Moment};
use super::*;
use crate::testing::{checkers, oidc_request};

const ISSUER: &str = "https://accounts.example";
const SECRET: &str = "the-client-secret";

/// A clock the test moves by hand.
#[derive(Clone, Default)]
struct FakeClock(Arc<AtomicU64>);

impl FakeClock {
    fn set(&self, second: u64) {
        self.0.store(second, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> Moment {
        Moment(self.0.load(Ordering::SeqCst))
    }
}

/// A grant's form fields, with whether it came with a Basic pair.
type Posted = (Vec<(&'static str, String)>, bool);

/// A provider that counts what it is asked, names `issuer` in its document, and answers the token
/// endpoint with `token`.
struct FakeSites {
    issuer: &'static str,
    token: Result<Value, PortError>,
    discoveries: AtomicUsize,
    fetches: AtomicUsize,
    /// Each grant posted.
    posted: std::sync::Mutex<Vec<Posted>>,
}

impl FakeSites {
    fn new(issuer: &'static str, token: Result<Value, PortError>) -> Self {
        Self {
            issuer,
            token,
            discoveries: AtomicUsize::new(0),
            fetches: AtomicUsize::new(0),
            posted: std::sync::Mutex::default(),
        }
    }
}

impl ProviderSites for FakeSites {
    fn discovery(&self, _: &Provider) -> impl Future<Output = Result<Discovery, PortError>> + Send {
        self.discoveries.fetch_add(1, Ordering::SeqCst);
        ready(Ok(Discovery {
            issuer: self.issuer.to_owned(),
            authorization_endpoint: address(&format!("{ISSUER}/authorize")),
            token_endpoint: address(&format!("{ISSUER}/token")),
            jwks_uri: address(&format!("{ISSUER}/keys")),
            token_endpoint_auth_methods_supported: None,
        }))
    }

    fn keys(
        &self,
        _: &Provider,
        path: &str,
    ) -> impl Future<Output = Result<KeySet, PortError>> + Send {
        assert_eq!(path, "/keys");
        self.fetches.fetch_add(1, Ordering::SeqCst);
        let Value::Object(document) = json!({"keys": [{"kid": "one"}]}) else {
            unreachable!()
        };
        ready(Ok(KeySet::new(document).unwrap()))
    }

    fn token(
        &self,
        _: &Provider,
        path: &str,
        grant: &Grant,
    ) -> impl Future<Output = Result<Map<String, Value>, PortError>> + Send {
        assert_eq!(path, "/token");
        let posted = (grant.fields.clone(), grant.basic.is_some());
        self.posted.lock().unwrap().push(posted);
        ready(self.token.clone().map(|response| match response {
            Value::Object(response) => response,
            _ => unreachable!(),
        }))
    }
}

/// `vault`, which has the secret, or none.
struct FakeVault(Option<&'static str>);

impl SecretStore for FakeVault {
    fn client_secret(
        &self,
        _: &str,
    ) -> impl Future<Output = Result<ClientSecret, PortError>> + Send {
        ready(
            self.0
                .and_then(|secret| ClientSecret::new(secret.to_owned()))
                .ok_or(PortError::Refused),
        )
    }
}

fn oidc(
    sites: FakeSites,
    vault: FakeVault,
    clock: FakeClock,
) -> Oidc<FakeSites, FakeVault, FakeClock> {
    let bases = BTreeMap::from([(ISSUER.to_owned(), Reach::Base("http://idp:5556".to_owned()))]);
    let ports = Ports {
        requests: checkers(),
        sites,
        secrets: vault,
        clock,
    };
    Oidc::new(&providers(&bases).unwrap(), ports)
}

fn exchange(issuer: &str) -> Exchange {
    Exchange {
        project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
        issuer: issuer.to_owned(),
        client_id: "xor-console".to_owned(),
        code: "the-code".to_owned(),
        verifier: "v".repeat(43),
        redirect_uri: "https://xor.example/callback".to_owned(),
        request: oidc_request("0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01", issuer),
        client_assertion: None,
    }
}

fn answering(token: Result<Value, PortError>) -> FakeSites {
    FakeSites::new(ISSUER, token)
}

#[tokio::test]
async fn a_provider_is_fetched_once_and_kept() {
    let oidc = oidc(
        answering(Ok(json!({}))),
        FakeVault(None),
        FakeClock::default(),
    );
    for _ in 0..3 {
        let known = oidc.provider(ISSUER, Some("one")).await.unwrap();
        let sign_in = known.endpoints.sign_in.unwrap();
        assert_eq!(sign_in.authorization, format!("{ISSUER}/authorize"));
    }
    assert_eq!(oidc.ports.sites.discoveries.load(Ordering::SeqCst), 1);
    assert_eq!(oidc.ports.sites.fetches.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn an_unknown_key_id_fetches_again_at_most_once_a_minute() {
    let clock = FakeClock::default();
    let oidc = oidc(answering(Ok(json!({}))), FakeVault(None), clock.clone());
    for second in [0, 1, 30, 59, 60, 61, 119, 120] {
        clock.set(second);
        oidc.provider(ISSUER, Some("unknown")).await.unwrap();
    }
    assert_eq!(oidc.ports.sites.fetches.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn a_document_of_another_issuer_fetches_no_key_set() {
    let sites = FakeSites::new("https://evil.example", Ok(json!({})));
    let oidc = oidc(sites, FakeVault(None), FakeClock::default());
    assert_eq!(
        oidc.provider(ISSUER, None).await.unwrap_err(),
        OidcError::Discovery(DiscoveryError::OtherIssuer)
    );
    assert_eq!(oidc.ports.sites.fetches.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn an_issuer_not_configured_is_refused() {
    let oidc = oidc(
        answering(Ok(json!({}))),
        FakeVault(Some(SECRET)),
        FakeClock::default(),
    );
    let other = "https://other.example";
    assert_eq!(
        oidc.provider(other, None).await.unwrap_err(),
        OidcError::NotConfigured
    );
    assert_eq!(
        oidc.exchange(&exchange(other), protocol::unix_now())
            .await
            .unwrap_err(),
        OidcError::NotConfigured
    );
}

#[tokio::test]
async fn a_code_is_exchanged_for_the_providers_token_response() {
    let response = json!({"id_token": "t", "token_type": "Bearer"});
    let oidc = oidc(
        answering(Ok(response.clone())),
        FakeVault(Some(SECRET)),
        FakeClock::default(),
    );
    let answered = oidc
        .exchange(&exchange(ISSUER), protocol::unix_now())
        .await
        .unwrap();
    assert_eq!(Value::Object(answered), response);
    let posted = oidc.ports.sites.posted.lock().unwrap().clone();
    assert!(posted.iter().all(|(_, basic)| *basic));
}

/// A client assertion is sent in place of the client secret, which `vault` is never asked for,
/// and the provider's answer is given as it is.
#[tokio::test]
async fn a_code_with_a_client_assertion_is_exchanged_without_asking_vault() {
    let response = json!({"id_token": "t", "token_type": "Bearer"});
    let oidc = oidc(
        answering(Ok(response.clone())),
        FakeVault(None),
        FakeClock::default(),
    );
    let asked = Exchange {
        client_assertion: Some("the.assertion.jwt".to_owned()),
        ..exchange(ISSUER)
    };
    let answered = oidc.exchange(&asked, protocol::unix_now()).await.unwrap();
    assert_eq!(Value::Object(answered), response);
    let posted = oidc.ports.sites.posted.lock().unwrap().clone();
    let [(fields, false)] = posted.as_slice() else {
        panic!("one grant without a Basic pair, not {}", posted.len());
    };
    let named = |name: &str| fields.iter().any(|(field, _)| *field == name);
    assert!(named("client_assertion") && !named("client_secret"));
}

/// Signed requests: an exchange whose request is not one `conductor` signed for a code exchange,
/// within its time, or names another project or issuer, asks neither `vault` nor the provider.
#[tokio::test]
async fn an_exchange_its_signed_request_does_not_name_asks_nothing() {
    let oidc = oidc(
        answering(Ok(json!({"id_token": "t"}))),
        FakeVault(Some(SECRET)),
        FakeClock::default(),
    );
    let mut refused = Vec::new();
    for request in [
        oidc_request("6b1d2f0c-9a01-4c4e-9d55-0b0e7f4e7c55", ISSUER),
        oidc_request(
            "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01",
            "https://other.example",
        ),
        protocol::SIGNED_REQUEST_EXAMPLE.to_owned(),
        String::new(),
    ] {
        let mut asked = exchange(ISSUER);
        asked.request = request;
        refused.push((asked, protocol::unix_now()));
    }
    refused.push((exchange(ISSUER), protocol::unix_now() + 151));
    for (asked, now) in refused {
        assert_eq!(
            oidc.exchange(&asked, now).await.unwrap_err(),
            OidcError::NotSigned
        );
    }
    assert_eq!(oidc.ports.sites.discoveries.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn each_failure_of_an_exchange_is_its_own_error() {
    let refused = Err(PortError::Refused);
    let echoed = Ok(json!({"error": format!("bad secret {SECRET}")}));
    for (sites, vault, error) in [
        (
            answering(Ok(json!({}))),
            FakeVault(None),
            OidcError::NoSecret,
        ),
        (
            answering(refused),
            FakeVault(Some(SECRET)),
            OidcError::Refused,
        ),
        (
            answering(echoed),
            FakeVault(Some(SECRET)),
            OidcError::Unavailable,
        ),
    ] {
        let oidc = oidc(sites, vault, FakeClock::default());
        assert_eq!(
            oidc.exchange(&exchange(ISSUER), protocol::unix_now())
                .await
                .unwrap_err(),
            error
        );
    }
}
