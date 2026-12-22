//! Each trusted provider, through `link`, at the base URL the operator configured for its issuer
//! and nowhere else, and a key set the operator placed at another origin at that origin only: an
//! address a discovery document names reaches egress only as a path below one of them.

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

/// A client per provider, each held to its base URL, and one per key set origin the operator
/// configured, held to that origin.
pub struct ProviderLinks {
    clients: BTreeMap<String, Link>,
    key_sets: BTreeMap<String, Link>,
}

/// A client of `base`, reading at most what a provider may answer.
fn client_of(base: &str) -> Result<Link, ClientError> {
    Ok(Link::new(base)?.with_answer_limit(ANSWER_LIMIT_BYTES))
}

impl ProviderLinks {
    /// A client per provider of `providers`, from each one's base URL, and one for each key set
    /// origin.
    ///
    /// # Errors
    ///
    /// When a client cannot be built.
    pub fn new(providers: &Providers) -> Result<Self, ClientError> {
        let clients = providers
            .iter()
            .map(|provider| Ok((provider.issuer().to_owned(), client_of(provider.base())?)))
            .collect::<Result<_, ClientError>>()?;
        let key_sets = providers
            .iter()
            .filter_map(|provider| Some((provider.issuer(), provider.keys()?)))
            .map(|(issuer, keys)| Ok((issuer.to_owned(), client_of(keys)?)))
            .collect::<Result<_, ClientError>>()?;
        Ok(Self { clients, key_sets })
    }

    fn client(&self, provider: &Provider) -> Result<&Link, PortError> {
        self.clients
            .get(provider.issuer())
            .ok_or(PortError::Refused)
    }

    /// The client the key set is fetched through: the one of its configured origin when the
    /// provider has one, and otherwise the base URL's.
    fn key_set_client(&self, provider: &Provider) -> Result<&Link, PortError> {
        if provider.keys().is_none() {
            return self.client(provider);
        }
        self.key_sets
            .get(provider.issuer())
            .ok_or(PortError::Refused)
    }

    /// The JSON at `path` below `client`'s base URL, when it answers 200.
    async fn read<T: DeserializeOwned>(client: &Link, path: &str) -> Result<T, PortError> {
        let asked = Outgoing {
            method: "GET",
            path,
            bearer: None,
            body: None,
        };
        let answer = client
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
        let client = self.client(provider)?;
        let document: Document = Self::read(client, &provider.discovery_path()).await?;
        Ok(document.read())
    }

    async fn keys(&self, provider: &Provider, path: &str) -> Result<KeySet, PortError> {
        let document: Map<String, Value> = Self::read(self.key_set_client(provider)?, path).await?;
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
