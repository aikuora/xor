//! Answering `conductor` about a trusted provider, and exchanging a code with it, with the client
//! assertion `conductor` signed or the project's client secret: each provider is reached only at
//! its configured base URL, and its key set there or at its configured origin, believed only once
//! its discovery document passes the checks, and asked again only as the cache's rules say. A
//! provider believed only for its key set exchanges no code.

use std::collections::BTreeMap;

use protocol::{Purpose, RequestCheckers};
use serde_json::{Map, Value};
use tokio::sync::Mutex;

use super::domain::{
    Cache, ClientSecret, DiscoveryError, Exchange, Grant, Known, Provider, Providers, Step, check,
    token,
};
use super::ports::{Clock, PortError, ProviderSites, SecretStore};

/// Why `conductor` gets no answer; no message holds the client secret.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum OidcError {
    #[error(
        "refused: not a request conductor signed for this code exchange, naming its project and issuer"
    )]
    NotSigned,
    #[error("the issuer is not a provider egress is configured to reach")]
    NotConfigured,
    #[error("{0}")]
    Discovery(DiscoveryError),
    #[error("the provider could not be reached, or did not answer as OIDC says")]
    Unavailable,
    #[error("the project has no client secret for this provider")]
    NoSecret,
    #[error("the provider refused the code exchange")]
    Refused,
    #[error("egress believes this provider only for its key set, so it exchanges no code with it")]
    KeysOnly,
}

/// The ports the OIDC requests need, apart so they are given as one, with the keys a code
/// exchange's request is checked with.
pub struct Ports<S, V, C> {
    pub requests: RequestCheckers,
    pub sites: S,
    pub secrets: V,
    pub clock: C,
}

/// One configured provider and what is kept of it, locked while it is asked, so two requests
/// never ask one provider at once.
struct Entry {
    provider: Provider,
    cache: Mutex<Cache>,
}

/// The OIDC requests, over the providers egress is configured to reach.
pub struct Oidc<S, V, C> {
    ports: Ports<S, V, C>,
    entries: BTreeMap<String, Entry>,
}

impl<S: ProviderSites, V: SecretStore, C: Clock> Oidc<S, V, C> {
    #[must_use]
    pub fn new(providers: &Providers, ports: Ports<S, V, C>) -> Self {
        let entries = providers
            .iter()
            .map(|provider| {
                let entry = Entry {
                    provider: provider.clone(),
                    cache: Mutex::new(Cache::default()),
                };
                (provider.issuer().to_owned(), entry)
            })
            .collect();
        Self { ports, entries }
    }

    /// The endpoints and key set of the provider `issuer`, holding the key `kid` when a token named
    /// one and the provider may be asked again.
    ///
    /// # Errors
    ///
    /// When the issuer is not configured, or the provider cannot be believed or reached.
    pub async fn provider(&self, issuer: &str, kid: Option<&str>) -> Result<Known, OidcError> {
        self.known(self.entry(issuer)?, kid).await
    }

    /// The provider's token response to `exchange`'s code, once its request checks, at `now`, as
    /// one `conductor` signed for it: posted with the client assertion `conductor` signed, when it
    /// gave one, or else with the project's client secret from `vault`.
    ///
    /// # Errors
    ///
    /// When its request does not check or names another project or issuer, the issuer is not
    /// configured, is believed only for its key set, the project has no
    /// client secret for it, the provider refuses the exchange, or cannot be believed or reached.
    pub async fn exchange(
        &self,
        exchange: &Exchange,
        now: i64,
    ) -> Result<Map<String, Value>, OidcError> {
        let signed = (self.ports.requests).check(&exchange.request, Purpose::OidcClient, now);
        if !signed.is_ok_and(|claims| exchange.is_named_by(&claims)) {
            return Err(OidcError::NotSigned);
        }
        let entry = self.entry(&exchange.issuer)?;
        let known = self.known(entry, None).await?;
        let sign_in = known.endpoints.sign_in.ok_or(OidcError::KeysOnly)?;
        let (grant, secret) = if let Some(assertion) = &exchange.client_assertion {
            (Grant::asserted(exchange, assertion), None)
        } else {
            let secret = self.secret(&exchange.request).await?;
            (Grant::new(exchange, &secret, sign_in.auth), Some(secret))
        };
        let response = self
            .ports
            .sites
            .token(&entry.provider, &sign_in.token, &grant)
            .await
            .map_err(|error| match error {
                PortError::Refused => OidcError::Refused,
                PortError::Unavailable => OidcError::Unavailable,
            })?;
        match secret {
            Some(secret) => token(response, &secret).ok_or(OidcError::Unavailable),
            None => Ok(response),
        }
    }

    /// The project's client secret for the provider `request` names, from `vault`.
    async fn secret(&self, request: &str) -> Result<ClientSecret, OidcError> {
        self.ports
            .secrets
            .client_secret(request)
            .await
            .map_err(|error| match error {
                PortError::Refused => OidcError::NoSecret,
                PortError::Unavailable => OidcError::Unavailable,
            })
    }

    fn entry(&self, issuer: &str) -> Result<&Entry, OidcError> {
        self.entries.get(issuer).ok_or(OidcError::NotConfigured)
    }

    /// What is kept of `entry`'s provider, fetched again first when the cache's rules say so.
    async fn known(&self, entry: &Entry, kid: Option<&str>) -> Result<Known, OidcError> {
        let mut cache = entry.cache.lock().await;
        let now = self.ports.clock.now();
        match cache.step(kid, now) {
            Step::Kept(known) => return Ok(known),
            Step::Wait => return Err(OidcError::Unavailable),
            Step::Fetch => cache.asked(now),
        }
        let sites = &self.ports.sites;
        let unavailable = |_: PortError| OidcError::Unavailable;
        let discovery = sites
            .discovery(&entry.provider)
            .await
            .map_err(unavailable)?;
        let endpoints = check(&entry.provider, &discovery).map_err(OidcError::Discovery)?;
        let keys = sites
            .keys(&entry.provider, &endpoints.keys)
            .await
            .map_err(unavailable)?;
        let known = Known {
            endpoints,
            keys,
            fetched: now,
        };
        cache.keep(known.clone());
        Ok(known)
    }
}

#[cfg(test)]
mod tests;
