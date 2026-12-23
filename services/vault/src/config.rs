//! Vault's configuration, read from the environment and checked before anything starts. Every
//! secret is read from a file whose path the environment names.

use std::net::SocketAddr;
use std::path::PathBuf;

use ::config::{ServerFiles, SettingError, Settings, every_interface};

const ADDRESS: &str = "XOR_VAULT_ADDRESS";
const DATABASE_URL: &str = "XOR_VAULT_DATABASE_URL";
const MIGRATION_DATABASE_URL: &str = "XOR_VAULT_MIGRATION_DATABASE_URL";
const OPENBAO_URL: &str = "XOR_VAULT_OPENBAO_URL";
const OPENBAO_TOKEN_FILE: &str = "XOR_VAULT_OPENBAO_TOKEN_FILE";
const CONDUCTOR_KEY_FILE: &str = "XOR_VAULT_CONDUCTOR_KEY_FILE";
const EGRESS_KEY_FILE: &str = "XOR_VAULT_EGRESS_KEY_FILE";
const TLS_CERT_FILE: &str = "XOR_VAULT_TLS_CERT_FILE";
const TLS_KEY_FILE: &str = "XOR_VAULT_TLS_KEY_FILE";
const CA_FILE: &str = "XOR_VAULT_CA_FILE";
const DEFAULT_ADDRESS: SocketAddr = every_interface(8080);

/// What `vault serve` needs.
pub struct ServeConfig {
    pub address: SocketAddr,
    /// The certificate and key vault serves TLS with.
    pub tls: ServerFiles,
    /// Connects as the application role, which owns nothing and cannot bypass row-level security.
    pub database_url: String,
    /// `OpenBao`, which holds the master key in its Transit engine: an https URL.
    pub openbao_url: String,
    /// The installation's authority, the only one trusted for `OpenBao`.
    pub authority: PathBuf,
    /// A token allowed only to encrypt and decrypt with the master key.
    pub openbao_token: String,
    /// The service key each caller sends.
    pub conductor_key: String,
    pub egress_key: String,
}

impl ServeConfig {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        Ok(Self {
            address: settings.address(ADDRESS, DEFAULT_ADDRESS)?,
            tls: settings.server_files(TLS_CERT_FILE, TLS_KEY_FILE)?,
            database_url: settings.postgres_url(DATABASE_URL)?,
            openbao_url: settings.internal_url(OPENBAO_URL)?,
            authority: settings.file(CA_FILE)?,
            openbao_token: settings.secret_file(OPENBAO_TOKEN_FILE)?,
            conductor_key: settings.secret_file(CONDUCTOR_KEY_FILE)?,
            egress_key: settings.secret_file(EGRESS_KEY_FILE)?,
        })
    }
}

/// The URL `vault migrate` connects with, as the role that owns the tables.
pub fn migration_database_url(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<String, SettingError> {
    settings.postgres_url(MIGRATION_DATABASE_URL)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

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
            (
                DATABASE_URL,
                "postgres://xor_vault@db/vault?sslmode=verify-full&sslrootcert=/run/secrets/ca"
                    .to_owned(),
            ),
            (OPENBAO_URL, "https://openbao:8200".to_owned()),
            (CA_FILE, secret("ca.pem", "the authority")),
            (OPENBAO_TOKEN_FILE, secret("token", "a-token")),
            (CONDUCTOR_KEY_FILE, secret("conductor", "conductor-key")),
            (EGRESS_KEY_FILE, secret("egress", "egress-key")),
            (TLS_CERT_FILE, secret("vault.pem", "a certificate")),
            (TLS_KEY_FILE, secret("vault.key", "a key")),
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
        assert!(config.tls.certificate.ends_with("vault.pem"));
        assert!(config.tls.key.ends_with("vault.key"));
        assert!(config.authority.ends_with("ca.pem"));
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
            (TLS_CERT_FILE, "/nowhere/vault.pem"),
            (TLS_KEY_FILE, "/nowhere/vault.key"),
            (CA_FILE, "/nowhere/ca.pem"),
            (OPENBAO_URL, "http://openbao:8200"),
            (DATABASE_URL, "postgres://xor_vault@db/vault"),
            (
                DATABASE_URL,
                "postgres://xor_vault@db/vault?sslmode=require",
            ),
        ] {
            assert!(read(with(name, value)).is_err(), "{name}={value}");
        }
        assert_eq!(
            migration_database_url(&Settings::new(|_: &str| None)).unwrap_err(),
            SettingError::Missing(MIGRATION_DATABASE_URL.to_owned())
        );
    }
}
