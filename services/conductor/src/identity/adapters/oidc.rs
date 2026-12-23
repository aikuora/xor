//! The OIDC relying party, `openidconnect`: it builds the authorization request with its own random
//! state, nonce and PKCE verifier, and verifies an ID token's signature, issuer, audience, expiry
//! and nonce against the key set `egress` answered, then reads the team issuer's role claim beside
//! the standard ones. Only RS256 is accepted, the library's default and what Dex and the common
//! providers sign with, so no token chooses `none` or a shared secret.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use openidconnect::core::{
    CoreAuthPrompt, CoreAuthenticationFlow, CoreClient, CoreGenderClaim, CoreIdTokenVerifier,
    CoreJsonWebKeySet, CoreJweContentEncryptionAlgorithm, CoreJwsSigningAlgorithm,
};
use openidconnect::{
    AdditionalClaims, AuthUrl, ClaimsVerificationError, ClientId, CsrfToken, IdToken, IssuerUrl,
    LoginHint, Nonce, PkceCodeChallenge, RedirectUrl, SignatureVerificationError,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::ports::{Authorization, Expected, RelyingParty, Request, Unverified, Verified};

/// How many random bytes a governance client's one-time code holds.
const CODE_BYTES: u32 = 32;

/// The relying party; it holds nothing, since every request names its provider.
#[derive(Debug, Clone, Copy, Default)]
pub struct Oidc;

/// The claims read beside the standard ones: the team issuer's role claim, whatever its form, which
/// the domain judges; any other provider's token leaves it absent, or it is never read.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct RoleClaim {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    xor_project_admin: Option<Value>,
}

impl AdditionalClaims for RoleClaim {}

/// An ID token with the role claim.
type ClaimedIdToken =
    IdToken<RoleClaim, CoreGenderClaim, CoreJweContentEncryptionAlgorithm, CoreJwsSigningAlgorithm>;

/// The key id an ID token's header names, which the library does not expose.
fn kid(id_token: &str) -> Option<String> {
    let header = id_token.split('.').next()?;
    let header: Value = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(header).ok()?).ok()?;
    header.get("kid")?.as_str().map(str::to_owned)
}

impl RelyingParty for Oidc {
    fn authorization(&self, request: &Request<'_>) -> Result<Authorization, Unverified> {
        let refused = |_| Unverified::Refused;
        let issuer = IssuerUrl::new(request.issuer.to_owned()).map_err(refused)?;
        let endpoint = AuthUrl::new(request.authorization_endpoint.to_owned()).map_err(refused)?;
        let redirect = RedirectUrl::new(request.redirect_uri.to_owned()).map_err(refused)?;
        let client = CoreClient::new(
            ClientId::new(request.client_id.to_owned()),
            issuer,
            CoreJsonWebKeySet::new(Vec::new()),
        )
        .set_auth_uri(endpoint)
        .set_redirect_uri(redirect);
        let (challenge, verifier) = PkceCodeChallenge::new_random_sha256();
        let mut asked = client
            .authorize_url(
                CoreAuthenticationFlow::AuthorizationCode,
                CsrfToken::new_random,
                Nonce::new_random,
            )
            .set_pkce_challenge(challenge);
        if request.reauthenticate {
            asked = asked
                .add_prompt(CoreAuthPrompt::Login)
                .set_max_age(Duration::ZERO);
        }
        if let Some(hint) = request.login_hint {
            asked = asked.set_login_hint(LoginHint::new(hint.to_owned()));
        }
        let (url, state, nonce) = asked.url();
        Ok(Authorization {
            url: url.to_string(),
            state: state.secret().clone(),
            nonce: nonce.secret().clone(),
            verifier: verifier.secret().clone(),
        })
    }

    fn verify(&self, id_token: &str, expected: &Expected<'_>) -> Result<Verified, Unverified> {
        let token: ClaimedIdToken = id_token.parse().map_err(|_| Unverified::Refused)?;
        let key_set: CoreJsonWebKeySet =
            serde_json::from_value(Value::Object(expected.key_set.clone()))
                .map_err(|_| Unverified::Refused)?;
        let issuer = IssuerUrl::new(expected.issuer.to_owned()).map_err(|_| Unverified::Refused)?;
        let verifier = CoreIdTokenVerifier::new_public_client(
            ClientId::new(expected.client_id.to_owned()),
            issuer,
            key_set,
        );
        let nonce = Nonce::new(expected.nonce.to_owned());
        match token.claims(&verifier, &nonce) {
            Ok(claims) => Ok(Verified {
                subject: claims.subject().to_string(),
                auth_time: claims.auth_time().map(|moment| moment.timestamp()),
                project_admin: claims.additional_claims().xor_project_admin.clone(),
            }),
            Err(ClaimsVerificationError::SignatureVerification(
                SignatureVerificationError::NoMatchingKey,
            )) => kid(id_token).map_or(Err(Unverified::Refused), |kid| {
                Err(Unverified::UnknownKey(kid))
            }),
            Err(_) => Err(Unverified::Refused),
        }
    }

    fn code(&self) -> String {
        CsrfToken::new_random_len(CODE_BYTES).secret().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(reauthenticate: bool) -> Authorization {
        hinted(reauthenticate, None)
    }

    fn hinted(reauthenticate: bool, login_hint: Option<&str>) -> Authorization {
        let request = Request {
            issuer: "https://accounts.acme.example",
            client_id: "xor-acme",
            authorization_endpoint: "https://accounts.acme.example/authorize",
            redirect_uri: "https://xor.acme.example/v1/sign-in/callback",
            reauthenticate,
            login_hint,
        };
        Oidc.authorization(&request).unwrap()
    }

    fn query(url: &str) -> Vec<(String, String)> {
        link::Url::parse(url)
            .unwrap()
            .query_pairs()
            .map(|(name, value)| (name.into_owned(), value.into_owned()))
            .collect()
    }

    fn value<'a>(pairs: &'a [(String, String)], name: &str) -> Option<&'a str> {
        pairs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn a_sign_in_asks_for_a_code_with_pkce_and_the_openid_scope_only() {
        let made = request(false);
        assert!(
            made.url
                .starts_with("https://accounts.acme.example/authorize?")
        );
        let pairs = query(&made.url);
        assert_eq!(value(&pairs, "response_type"), Some("code"));
        assert_eq!(value(&pairs, "scope"), Some("openid"));
        assert_eq!(value(&pairs, "client_id"), Some("xor-acme"));
        assert_eq!(value(&pairs, "code_challenge_method"), Some("S256"));
        assert_eq!(value(&pairs, "state"), Some(made.state.as_str()));
        assert_eq!(value(&pairs, "nonce"), Some(made.nonce.as_str()));
        assert_eq!(
            value(&pairs, "redirect_uri"),
            Some("https://xor.acme.example/v1/sign-in/callback")
        );
        assert!(value(&pairs, "code_challenge").is_some());
        assert_eq!(value(&pairs, "prompt"), None);
        assert_eq!(value(&pairs, "max_age"), None);
        assert!(!made.url.contains(&made.verifier));
        assert_ne!(request(false).state, made.state, "each one is random");
    }

    #[test]
    fn a_login_hint_is_forwarded_to_the_provider() {
        let pairs = query(&hinted(false, Some("ada@acme.example")).url);
        assert_eq!(value(&pairs, "login_hint"), Some("ada@acme.example"));
        assert_eq!(value(&query(&request(false).url), "login_hint"), None);
    }

    #[test]
    fn a_code_is_32_random_bytes_in_base64url() {
        let code = Oidc.code();
        assert_eq!(URL_SAFE_NO_PAD.decode(&code).unwrap().len(), 32);
        assert_ne!(Oidc.code(), code, "each one is random");
    }

    #[test]
    fn a_reauthentication_asks_the_person_to_sign_in_again_now() {
        let pairs = query(&request(true).url);
        assert_eq!(value(&pairs, "prompt"), Some("login"));
        assert_eq!(value(&pairs, "max_age"), Some("0"));
    }

    #[test]
    fn the_key_id_is_read_from_the_header_alone() {
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256","kid":"2026-12-key"}"#);
        assert_eq!(
            kid(&format!("{header}.e30.c2ln")).as_deref(),
            Some("2026-12-key")
        );
        let without = URL_SAFE_NO_PAD.encode(br#"{"alg":"RS256"}"#);
        assert_eq!(kid(&format!("{without}.e30.c2ln")), None);
        assert_eq!(kid("not a token"), None);
    }
}
