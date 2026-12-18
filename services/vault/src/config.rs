//! Vault's configuration, read from the environment and checked before anything starts. Every
//! secret is read from a file whose path the environment names.

use std::collections::BTreeMap;
use std::net::SocketAddr;

use ::config::{SettingError, Settings, every_interface, invalid};

use crate::credentials::Credential;
use crate::ids::ProjectId;

const ADDRESS: &str = "XOR_VAULT_ADDRESS";
const DATABASE_URL: &str = "XOR_VAULT_DATABASE_URL";
const MIGRATION_DATABASE_URL: &str = "XOR_VAULT_MIGRATION_DATABASE_URL";
const OPENBAO_URL: &str = "XOR_VAULT_OPENBAO_URL";
const OPENBAO_TOKEN_FILE: &str = "XOR_VAULT_OPENBAO_TOKEN_FILE";
const CONDUCTOR_KEY_FILE: &str = "XOR_VAULT_CONDUCTOR_KEY_FILE";
const EGRESS_KEY_FILE: &str = "XOR_VAULT_EGRESS_KEY_FILE";
const CREDENTIALS: &str = "XOR_VAULT_CREDENTIALS";
const DEFAULT_ADDRESS: SocketAddr = every_interface(8080);
const EXPECTED: &str =
    "a JSON object of project ids to objects of connector names to non-empty credentials";

/// Credentials in plain text, by project and connector.
pub type Configured = BTreeMap<ProjectId, BTreeMap<String, Credential>>;

/// What `vault serve` needs.
pub struct ServeConfig {
    pub address: SocketAddr,
    /// Connects as the application role, which owns nothing and cannot bypass row-level security.
    pub database_url: String,
    /// `OpenBao`, which holds the master key in its Transit engine.
    pub openbao_url: String,
    /// A token allowed only to encrypt and decrypt with the master key.
    pub openbao_token: String,
    /// The service key each caller sends.
    pub conductor_key: String,
    pub egress_key: String,
    /// The credentials the configuration gives, each only to its own project's connector.
    pub credentials: Configured,
}

impl ServeConfig {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        Ok(Self {
            address: settings.address(ADDRESS, DEFAULT_ADDRESS)?,
            database_url: settings.postgres_url(DATABASE_URL)?,
            openbao_url: settings.required(OPENBAO_URL)?,
            openbao_token: settings.secret_file(OPENBAO_TOKEN_FILE)?,
            conductor_key: settings.secret_file(CONDUCTOR_KEY_FILE)?,
            egress_key: settings.secret_file(EGRESS_KEY_FILE)?,
            credentials: credentials(settings)?,
        })
    }
}

/// The URL `vault migrate` connects with, as the role that owns the tables.
pub fn migration_database_url(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<String, SettingError> {
    settings.postgres_url(MIGRATION_DATABASE_URL)
}

/// `XOR_VAULT_CREDENTIALS`, which is optional: none when it is not set.
fn credentials(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Configured, SettingError> {
    let Some(text) = settings.optional(CREDENTIALS) else {
        return Ok(Configured::new());
    };
    let refused = || invalid(CREDENTIALS, EXPECTED);
    let read: BTreeMap<String, BTreeMap<String, String>> =
        serde_json::from_str(&text).map_err(|_| refused())?;
    read.into_iter()
        .map(|(project, connectors)| {
            let project = ProjectId::parse(&project).ok_or_else(refused)?;
            let connectors = connectors
                .into_iter()
                .map(|(connector, secret)| Some((connector, Credential::new(secret)?)))
                .collect::<Option<BTreeMap<_, _>>>()
                .ok_or_else(refused)?;
            Ok((project, connectors))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";

    /// A file holding `secret`, in a folder of this test process.
    fn secret(name: &str, secret: &str) -> String {
        let folder = std::env::temp_dir().join(format!("vault-config-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path: PathBuf = folder.join(name);
        std::fs::write(&path, format!("{secret}\n")).unwrap();
        path.display().to_string()
    }

    fn complete() -> Vec<(&'static str, String)> {
        vec![
            (DATABASE_URL, "postgres://db/vault".to_owned()),
            (OPENBAO_URL, "http://openbao:8200".to_owned()),
            (OPENBAO_TOKEN_FILE, secret("token", "a-token")),
            (CONDUCTOR_KEY_FILE, secret("conductor", "conductor-key")),
            (EGRESS_KEY_FILE, secret("egress", "egress-key")),
        ]
    }

    fn read(pairs: Vec<(&'static str, String)>) -> Result<ServeConfig, SettingError> {
        ServeConfig::read(&Settings::new(move |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.clone())
        }))
    }

    fn with(name: &'static str, value: &str) -> Vec<(&'static str, String)> {
        let mut pairs = complete();
        pairs.retain(|(key, _)| *key != name);
        pairs.push((name, value.to_owned()));
        pairs
    }

    #[test]
    fn a_complete_configuration_is_read_with_its_secrets_and_defaults() {
        let config = read(complete()).unwrap();
        assert_eq!(config.address.port(), 8080);
        assert_eq!(config.openbao_token, "a-token");
        assert_eq!(config.conductor_key, "conductor-key");
        assert_eq!(config.egress_key, "egress-key");
        assert!(config.credentials.is_empty());
        assert!(read(with(CREDENTIALS, "")).unwrap().credentials.is_empty());
    }

    #[test]
    fn configured_credentials_are_read_per_project_and_connector() {
        let text = format!(r#"{{"{PROJECT}": {{"notes": "a-key"}}}}"#);
        let config = read(with(CREDENTIALS, &text)).unwrap();
        let project = ProjectId::parse(PROJECT).unwrap();
        assert_eq!(config.credentials[&project]["notes"].reveal(), "a-key");
    }

    #[test]
    fn a_missing_or_invalid_setting_is_refused() {
        for skipped in 0..complete().len() {
            let mut partial = complete();
            partial.remove(skipped);
            assert!(read(partial).is_err());
        }
        for (name, value) in [
            (DATABASE_URL, "mysql://db"),
            (ADDRESS, "everywhere"),
            (CREDENTIALS, r#"{"notes": "a-key"}"#),
            (CREDENTIALS, r#"{"not-a-project": {"notes": "a-key"}}"#),
            (
                CREDENTIALS,
                r#"{"0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01": {"notes": ""}}"#,
            ),
            (CREDENTIALS, "x"),
        ] {
            assert!(read(with(name, value)).is_err(), "{name}={value}");
        }
        assert_eq!(
            migration_database_url(&Settings::new(|_: &str| None)).unwrap_err(),
            SettingError::Missing(MIGRATION_DATABASE_URL.to_owned())
        );
    }
}
