//! Each trusted provider, through `link`, at the base URL the operator configured for its issuer
//! and nowhere else: an address a discovery document names reaches egress only as a path below
//! that base.

use std::collections::BTreeMap;

use link::{Basic, ClientError, Link, Outgoing};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::super::domain::{Discovery, Grant, KeySet, Provider, Providers};
use super::super::ports::{PortError, ProviderSites};
use super::addresses::address;

/// The largest answer egress reads from a provider: a discovery document, a key set or a token
/// response.
const ANSWER_LIMIT_BYTES: usize = 64 * 1024;
const OK: u16 = 200;

/// The fields of a discovery document egress reads, as written; it ignores every other.
#[derive(Deserialize)]
struct Document {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    jwks_uri: String,
    #[serde(default)]
    token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

impl Document {
    /// The document with each endpoint read as an address.
    fn read(self) -> Discovery {
        Discovery {
            issuer: self.issuer,
            authorization_endpoint: address(&self.authorization_endpoint),
            token_endpoint: address(&self.token_endpoint),
            jwks_uri: address(&self.jwks_uri),
            token_endpoint_auth_methods_supported: self.token_endpoint_auth_methods_supported,
        }
    }
}

/// A client per provider, each held to its base URL.
pub struct ProviderLinks {
    clients: BTreeMap<String, Link>,
}

impl ProviderLinks {
    /// A client per provider of `providers`, from each one's base URL.
    ///
    /// # Errors
    ///
    /// When a client cannot be built.
    pub fn new(providers: &Providers) -> Result<Self, ClientError> {
        let clients = providers
            .iter()
            .map(|provider| {
                let client = Link::new(provider.base())?.with_answer_limit(ANSWER_LIMIT_BYTES);
                Ok((provider.issuer().to_owned(), client))
            })
            .collect::<Result<_, ClientError>>()?;
        Ok(Self { clients })
    }

    fn client(&self, provider: &Provider) -> Result<&Link, PortError> {
        self.clients
            .get(provider.issuer())
            .ok_or(PortError::Refused)
    }

    /// The JSON at `path` below the provider's base URL, when it answers 200.
    async fn read<T: DeserializeOwned>(
        &self,
        provider: &Provider,
        path: &str,
    ) -> Result<T, PortError> {
        let asked = Outgoing {
            method: "GET",
            path,
            bearer: None,
            body: None,
        };
        let answer = self
            .client(provider)?
            .send(asked)
            .await
            .map_err(|_| PortError::Unavailable)?;
        if answer.status != OK {
            return Err(PortError::Unavailable);
        }
        answer.json().map_err(|_| PortError::Unavailable)
    }
}

impl ProviderSites for ProviderLinks {
    async fn discovery(&self, provider: &Provider) -> Result<Discovery, PortError> {
        let document: Document = self.read(provider, &provider.discovery_path()).await?;
        Ok(document.read())
    }

    async fn keys(&self, provider: &Provider, path: &str) -> Result<KeySet, PortError> {
        let document: Map<String, Value> = self.read(provider, path).await?;
        KeySet::new(document).ok_or(PortError::Unavailable)
    }

    async fn token(
        &self,
        provider: &Provider,
        path: &str,
        grant: &Grant,
    ) -> Result<Map<String, Value>, PortError> {
        let fields: Vec<(&str, &str)> = grant
            .fields
            .iter()
            .map(|(name, value)| (*name, value.as_str()))
            .collect();
        let basic = grant
            .basic
            .as_ref()
            .map(|(user, password)| Basic { user, password });
        let answer = self
            .client(provider)?
            .post_form(path, &fields, basic)
            .await
            .map_err(|_| PortError::Unavailable)?;
        match answer.status {
            OK => answer.json().map_err(|_| PortError::Unavailable),
            400..=499 => Err(PortError::Refused),
            _ => Err(PortError::Unavailable),
        }
    }
}
