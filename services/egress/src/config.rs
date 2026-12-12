//! Egress's configuration, read from the environment and checked before it listens.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use ::config::{SettingError, Settings, every_interface, invalid};

const ADDRESS: &str = "XOR_EGRESS_ADDRESS";
const CONDUCTOR_URL: &str = "XOR_EGRESS_CONDUCTOR_URL";
const VAULT_URL: &str = "XOR_EGRESS_VAULT_URL";
const CONNECTORS: &str = "XOR_EGRESS_CONNECTORS";
const DEFAULT_ADDRESS: SocketAddr = every_interface(8080);
const EXPECTED: &str = "a JSON object of connector names to base URLs";

pub struct Config {
    pub address: SocketAddr,
    /// `conductor`'s internal listener, where calls are recorded.
    pub conductor_url: String,
    /// `vault`'s credential API.
    pub vault_url: String,
    /// Each connector's external system, by its base URL.
    pub connectors: BTreeMap<String, String>,
}

impl Config {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        let connectors: BTreeMap<String, String> = settings.json(CONNECTORS, EXPECTED)?;
        if connectors.is_empty() {
            return Err(invalid(CONNECTORS, EXPECTED));
        }
        Ok(Self {
            address: settings.address(ADDRESS, DEFAULT_ADDRESS)?,
            conductor_url: settings.required(CONDUCTOR_URL)?,
            vault_url: settings.required(VAULT_URL)?,
            connectors,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMPLETE: [(&str, &str); 3] = [
        (CONDUCTOR_URL, "http://conductor:8081"),
        (VAULT_URL, "http://vault:8080"),
        (CONNECTORS, r#"{"notes": "http://notes:8080"}"#),
    ];

    fn read(pairs: &[(&str, &str)]) -> Result<Config, SettingError> {
        let pairs: BTreeMap<String, String> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Config::read(&Settings::new(move |name: &str| pairs.get(name).cloned()))
    }

    #[test]
    fn a_complete_configuration_is_read() {
        let config = read(&COMPLETE).unwrap();
        assert_eq!(config.connectors["notes"], "http://notes:8080");
        assert_eq!(config.address.port(), 8080);
    }

    #[test]
    fn a_missing_or_invalid_setting_is_refused() {
        for skipped in 0..COMPLETE.len() {
            let partial: Vec<_> = (0..COMPLETE.len())
                .filter(|index| *index != skipped)
                .map(|index| COMPLETE[index])
                .collect();
            assert!(read(&partial).is_err());
        }
        let mut empty = COMPLETE.to_vec();
        empty[2] = (CONNECTORS, "{}");
        assert!(read(&empty).is_err());
        let mut bad_address = COMPLETE.to_vec();
        bad_address.push((ADDRESS, "nowhere"));
        assert!(read(&bad_address).is_err());
    }
}
