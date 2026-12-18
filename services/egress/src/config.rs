//! Egress's configuration, read from the environment and checked before it listens.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use ::config::{SettingError, Settings, every_interface, invalid};

const ADDRESS: &str = "XOR_EGRESS_ADDRESS";
const CONDUCTOR_URL: &str = "XOR_EGRESS_CONDUCTOR_URL";
const VAULT_URL: &str = "XOR_EGRESS_VAULT_URL";
const VAULT_KEY_FILE: &str = "XOR_EGRESS_VAULT_KEY_FILE";
const CONNECTORS: &str = "XOR_EGRESS_CONNECTORS";
const DEFAULT_ADDRESS: SocketAddr = every_interface(8080);
const EXPECTED: &str = "a JSON object of connector names to base URLs";

pub struct Config {
    pub address: SocketAddr,
    /// `conductor`'s internal listener, where calls are recorded.
    pub conductor_url: String,
    /// `vault`'s credential API.
    pub vault_url: String,
    /// The service key egress sends `vault`, read from its file.
    pub vault_key: String,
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
            vault_key: settings.secret_file(VAULT_KEY_FILE)?,
            connectors,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file holding the service key, in a folder of this test process.
    fn key_file() -> String {
        let folder = std::env::temp_dir().join(format!("egress-config-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("vault-key");
        std::fs::write(&path, "egress-key\n").unwrap();
        path.display().to_string()
    }

    fn complete() -> Vec<(&'static str, String)> {
        vec![
            (CONDUCTOR_URL, "http://conductor:8081".to_owned()),
            (VAULT_URL, "http://vault:8080".to_owned()),
            (CONNECTORS, r#"{"notes": "http://notes:8080"}"#.to_owned()),
            (VAULT_KEY_FILE, key_file()),
        ]
    }

    fn read(pairs: Vec<(&'static str, String)>) -> Result<Config, SettingError> {
        let pairs: BTreeMap<&str, String> = pairs.into_iter().collect();
        Config::read(&Settings::new(move |name: &str| pairs.get(name).cloned()))
    }

    fn with(name: &'static str, value: &str) -> Vec<(&'static str, String)> {
        let mut pairs = complete();
        pairs.push((name, value.to_owned()));
        pairs
    }

    #[test]
    fn a_complete_configuration_is_read() {
        let config = read(complete()).unwrap();
        assert_eq!(config.connectors["notes"], "http://notes:8080");
        assert_eq!(config.address.port(), 8080);
        assert_eq!(config.vault_key, "egress-key");
    }

    #[test]
    fn a_missing_or_invalid_setting_is_refused() {
        for skipped in 0..complete().len() {
            let mut partial = complete();
            partial.remove(skipped);
            assert!(read(partial).is_err());
        }
        assert!(read(with(CONNECTORS, "{}")).is_err());
        assert!(read(with(ADDRESS, "nowhere")).is_err());
        assert!(read(with(VAULT_KEY_FILE, "/nowhere/vault-key")).is_err());
    }
}
