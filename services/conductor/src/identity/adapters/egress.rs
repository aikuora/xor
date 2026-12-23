//! `egress`'s outbound requests API, the only way conductor reaches an OIDC provider: a provider's
//! key set, with its authorization and token endpoints when one may sign in through it, and the
//! code exchange with the project's client secret, which `egress` opens and conductor never sees,
//! or, at the team issuer, with a client assertion signed with the engine's own key, asked with the
//! request conductor signs for that exchange.

use link::Link;
use protocol::{
    OidcClaims, OidcProvider, OidcProviderRequest, OidcToken, OidcTokenRequest, RequestPurpose,
};
use serde_json::Value;

use crate::requests::Requests;

use super::super::ports::{Discovered, EgressError, Exchange, Providers, Tokens};
use super::engine::EngineKey;

const PROVIDER: &str = "/v1/oidc/provider";
const TOKEN: &str = "/v1/oidc/token";

/// `egress`'s answers, as the outbound requests contract declares them.
const ANSWERED: u16 = 200;
const NOT_CONFIGURED: u16 = 404;
const REFUSED: u16 = 422;

#[derive(Clone)]
pub struct EgressApi {
    client: Link,
    requests: Requests,
    engine: EngineKey,
}

impl EgressApi {
    /// `egress` through `client`, each code exchange asked with a request signed by `requests`, and
    /// at the team issuer with a client assertion `engine` signs.
    pub fn new(client: Link, requests: Requests, engine: EngineKey) -> Self {
        Self {
            client,
            requests,
            engine,
        }
    }
}

/// What an answer other than success means.
fn refused(status: u16) -> EgressError {
    match status {
        NOT_CONFIGURED => EgressError::NotConfigured,
        REFUSED => EgressError::Refused,
        _ => EgressError::Unavailable,
    }
}

/// The tokens a session keeps from the provider's response: the ID token, which it must hold, and
/// the access token; a refresh token, never asked for, is dropped.
fn tokens(token: &OidcToken) -> Result<Tokens, EgressError> {
    let text = |name: &str| match token.response.get(name) {
        Some(Value::String(value)) => Some(value.clone()),
        _ => None,
    };
    Ok(Tokens {
        id_token: text("id_token").ok_or(EgressError::Unavailable)?,
        access_token: text("access_token"),
    })
}

impl Providers for EgressApi {
    async fn discover(&self, issuer: &str, kid: Option<&str>) -> Result<Discovered, EgressError> {
        let asked = OidcProviderRequest {
            issuer: issuer.to_owned(),
            kid: kid.map(str::to_owned),
        };
        let answer = self
            .client
            .post_json(PROVIDER, &asked)
            .await
            .map_err(|_| EgressError::Unavailable)?;
        if answer.status != ANSWERED {
            return Err(refused(answer.status));
        }
        let provider: OidcProvider = answer.json().map_err(|_| EgressError::Unavailable)?;
        Ok(Discovered {
            authorization_endpoint: provider.authorization_endpoint,
            token_endpoint: provider.token_endpoint,
            key_set: provider.key_set,
        })
    }

    async fn exchange(&self, exchange: &Exchange<'_>) -> Result<Tokens, EgressError> {
        let purpose = RequestPurpose::OidcClient(OidcClaims {
            issuer: exchange.issuer.to_owned(),
        });
        let request = self
            .requests
            .sign(exchange.project, purpose)
            .map_err(|_| EgressError::Unavailable)?;
        let client_assertion = exchange
            .assertion_audience
            .map(|audience| {
                let now = protocol::unix_now();
                self.engine.assertion(exchange.client_id, audience, now)
            })
            .transpose()
            .map_err(|_| EgressError::Unavailable)?;
        let asked = OidcTokenRequest {
            project_id: exchange.project.to_string(),
            issuer: exchange.issuer.to_owned(),
            client_id: exchange.client_id.to_owned(),
            code: exchange.code.to_owned(),
            verifier: exchange.verifier.to_owned(),
            redirect_uri: exchange.redirect_uri.to_owned(),
            request,
            client_assertion,
        };
        let answer = self
            .client
            .post_json(TOKEN, &asked)
            .await
            .map_err(|_| EgressError::Unavailable)?;
        if answer.status != ANSWERED {
            return Err(refused(answer.status));
        }
        tokens(&answer.json().map_err(|_| EgressError::Unavailable)?)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_refusal_of_egress_has_its_own_meaning() {
        assert_eq!(refused(404), EgressError::NotConfigured);
        assert_eq!(refused(422), EgressError::Refused);
        for status in [400, 409, 413, 500, 502] {
            assert_eq!(refused(status), EgressError::Unavailable, "{status}");
        }
    }

    #[test]
    fn a_session_keeps_the_id_and_access_tokens_and_never_a_refresh_token() {
        let response = |value: Value| OidcToken {
            response: value.as_object().unwrap().clone(),
        };
        let kept = tokens(&response(json!({
            "id_token": "id", "access_token": "access", "refresh_token": "refresh"
        })))
        .unwrap();
        assert_eq!(
            (kept.id_token.as_str(), kept.access_token.as_deref()),
            ("id", Some("access"))
        );
        assert!(tokens(&response(json!({"access_token": "access"}))).is_err());
        assert!(tokens(&response(json!({"id_token": 1}))).is_err());
    }
}
