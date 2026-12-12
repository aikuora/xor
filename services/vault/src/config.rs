//! Vault's configuration, read from the environment and checked before it listens.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use settings::{SettingError, Settings, every_interface, invalid};

use crate::credentials::Credential;

const ADDRESS: &str = "XOR_VAULT_ADDRESS";
const CREDENTIALS: &str = "XOR_VAULT_CREDENTIALS";
const DEFAULT_ADDRESS: SocketAddr = every_interface(8080);
const EXPECTED: &str = "a JSON object of connector names to non-empty credentials";

pub struct Config {
    pub address: SocketAddr,
    /// Each connector's credential.
    pub credentials: BTreeMap<String, Credential>,
}

impl Config {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        let pairs: BTreeMap<String, String> = settings.json(CREDENTIALS, EXPECTED)?;
        if pairs.is_empty() {
            return Err(invalid(CREDENTIALS, EXPECTED));
        }
        let credentials = pairs
            .into_iter()
            .map(|(connector, secret)| {
                Credential::new(secret)
                    .map(|credential| (connector, credential))
                    .ok_or_else(|| invalid(CREDENTIALS, EXPECTED))
            })
            .collect::<Result<_, _>>()?;
        Ok(Self {
            address: settings.address(ADDRESS, DEFAULT_ADDRESS)?,
            credentials,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(credentials: Option<&str>) -> Result<Config, SettingError> {
        let credentials = credentials.map(str::to_owned);
        Config::read(&Settings::new(move |name: &str| {
            (name == CREDENTIALS).then(|| credentials.clone()).flatten()
        }))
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
