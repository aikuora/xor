//! Vault's configuration, read from the environment and checked before it listens.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use crate::credentials::Credential;

const ADDRESS: &str = "XOR_VAULT_ADDRESS";
const CREDENTIALS: &str = "XOR_VAULT_CREDENTIALS";
const DEFAULT_ADDRESS: &str = "0.0.0.0:8080";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{0} is not an address and port")]
    InvalidAddress(&'static str),
    #[error("{CREDENTIALS} must be a JSON object of connector names to non-empty credentials")]
    InvalidCredentials,
}

pub struct Config {
    pub address: SocketAddr,
    /// Each connector's credential.
    pub credentials: BTreeMap<String, Credential>,
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::read(|name| std::env::var(name).ok())
    }

    fn read(variable: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let address = variable(ADDRESS)
            .unwrap_or_else(|| DEFAULT_ADDRESS.to_owned())
            .parse()
            .map_err(|_| ConfigError::InvalidAddress(ADDRESS))?;
        let text = variable(CREDENTIALS).ok_or(ConfigError::Missing(CREDENTIALS))?;
        Ok(Self {
            address,
            credentials: credentials(&text)?,
        })
    }
}

fn credentials(text: &str) -> Result<BTreeMap<String, Credential>, ConfigError> {
    let pairs: BTreeMap<String, String> =
        serde_json::from_str(text).map_err(|_| ConfigError::InvalidCredentials)?;
    if pairs.is_empty() {
        return Err(ConfigError::InvalidCredentials);
    }
    pairs
        .into_iter()
        .map(|(connector, secret)| {
            Credential::new(secret)
                .map(|credential| (connector, credential))
                .ok_or(ConfigError::InvalidCredentials)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(credentials: Option<&str>) -> Result<Config, ConfigError> {
        let credentials = credentials.map(str::to_owned);
        Config::read(move |name| (name == CREDENTIALS).then(|| credentials.clone()).flatten())
    }

    #[test]
    fn credentials_are_read_per_connector() {
        let config = read(Some(r#"{"notes": "a-key"}"#)).unwrap();
        assert_eq!(config.credentials["notes"].reveal(), "a-key");
        assert_eq!(config.address.port(), 8080);
    }

    #[test]
    fn missing_or_invalid_credentials_are_refused() {
        for text in [
            None,
            Some("[]"),
            Some("{}"),
            Some(r#"{"notes": ""}"#),
            Some("x"),
        ] {
            assert!(read(text).is_err(), "{text:?}");
        }
    }
}
