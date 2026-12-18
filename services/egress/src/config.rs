//! Egress's configuration, read from the environment and checked before it listens.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use ::config::{SettingError, Settings, every_interface, invalid};

use crate::oidc::{Providers, providers as read_providers};

const ADDRESS: &str = "XOR_EGRESS_ADDRESS";
const CONDUCTOR_URL: &str = "XOR_EGRESS_CONDUCTOR_URL";
const VAULT_URL: &str = "XOR_EGRESS_VAULT_URL";
const VAULT_KEY_FILE: &str = "XOR_EGRESS_VAULT_KEY_FILE";
const CONNECTORS: &str = "XOR_EGRESS_CONNECTORS";
const PROVIDERS: &str = "XOR_EGRESS_PROVIDERS";
const DEFAULT_ADDRESS: SocketAddr = every_interface(8080);
const EXPECTED: &str = "a JSON object of connector names to base URLs";
const PROVIDERS_EXPECTED: &str =
    "a JSON object of OIDC issuers to base URLs, each an http or https URL";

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
    /// Each trusted OIDC provider, by the base URL egress reaches its issuer at; none when the
    /// setting is absent or empty.
    pub providers: Providers,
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
            providers: providers(settings)?,
        })
    }
}

/// The providers of `XOR_EGRESS_PROVIDERS`, none when it is not set or set to nothing.
fn providers(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Providers, SettingError> {
    if settings.optional(PROVIDERS).is_none() {
        return Ok(Providers::default());
    }
    let bases: BTreeMap<String, String> = settings.json(PROVIDERS, PROVIDERS_EXPECTED)?;
    read_providers(&bases).map_err(|_| invalid(PROVIDERS, PROVIDERS_EXPECTED))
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
        assert_eq!(config.providers, Providers::default());
    }

    #[test]
    fn providers_are_optional_and_checked() {
        for absent in ["", "{}"] {
            assert_eq!(
                read(with(PROVIDERS, absent)).unwrap().providers,
                Providers::default()
            );
        }
        let bases = r#"{"http://localhost:5556/dex": "http://dex:5556"}"#;
        let providers = read(with(PROVIDERS, bases)).unwrap().providers;
        assert_eq!(providers.iter().count(), 1);
        for refused in [
            "[]",
            r#"{"accounts.example": "http://idp"}"#,
            r#"{"https://accounts.example": "file:///etc"}"#,
            r#"{"https://accounts.example": 1}"#,
        ] {
            assert!(read(with(PROVIDERS, refused)).is_err(), "{refused}");
        }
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
