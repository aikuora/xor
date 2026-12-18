//! Conductor's configuration, read from the environment and checked before anything starts.

use std::fmt;
use std::net::SocketAddr;

use ::config::{SettingError, Settings, every_interface, invalid};

const DATABASE_URL: &str = "XOR_CONDUCTOR_DATABASE_URL";
const MIGRATION_DATABASE_URL: &str = "XOR_CONDUCTOR_MIGRATION_DATABASE_URL";
const PLATFORM_ADDRESS: &str = "XOR_CONDUCTOR_PLATFORM_ADDRESS";
const INTERNAL_ADDRESS: &str = "XOR_CONDUCTOR_INTERNAL_ADDRESS";
const VAULT_URL: &str = "XOR_CONDUCTOR_VAULT_URL";
const VAULT_KEY_FILE: &str = "XOR_CONDUCTOR_VAULT_KEY_FILE";
const DEFAULT_PLATFORM_ADDRESS: SocketAddr = every_interface(8080);
const DEFAULT_INTERNAL_ADDRESS: SocketAddr = every_interface(8081);

/// What `conductor serve` needs.
pub struct ServeConfig {
    /// Connects as the application role, which owns nothing and cannot bypass row-level security.
    pub database_url: String,
    /// Where the platform API listens: apps and people.
    pub platform_address: SocketAddr,
    /// Where the internal APIs listen: only the platform's own units reach it.
    pub internal_address: SocketAddr,
    /// `vault`'s credential API, an http or https URL.
    pub vault_url: String,
    /// The service key conductor sends `vault`, read from its file.
    pub vault_key: String,
}

/// Every setting but the service key, which is never shown.
impl fmt::Debug for ServeConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServeConfig")
            .field("platform_address", &self.platform_address)
            .field("internal_address", &self.internal_address)
            .field("vault_url", &self.vault_url)
            .finish_non_exhaustive()
    }
}

impl ServeConfig {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        Ok(Self {
            database_url: database_url(settings, DATABASE_URL)?,
            platform_address: settings.address(PLATFORM_ADDRESS, DEFAULT_PLATFORM_ADDRESS)?,
            internal_address: settings.address(INTERNAL_ADDRESS, DEFAULT_INTERNAL_ADDRESS)?,
            vault_url: vault_url(settings)?,
            vault_key: settings.secret_file(VAULT_KEY_FILE)?,
        })
    }
}

/// The URL `conductor install` connects with, as the application role.
pub fn application_database_url(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<String, SettingError> {
    database_url(settings, DATABASE_URL)
}

/// The URL `conductor migrate` connects with, as the role that owns the tables.
pub fn migration_database_url(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<String, SettingError> {
    database_url(settings, MIGRATION_DATABASE_URL)
}

/// `vault`'s base URL: http or https, with a host.
fn vault_url(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<String, SettingError> {
    let url = settings.required(VAULT_URL)?;
    let base = link::Url::parse(&url).map_err(|_| invalid(VAULT_URL, "an http or https URL"))?;
    if matches!(base.scheme(), "http" | "https") && base.has_host() {
        Ok(url)
    } else {
        Err(invalid(VAULT_URL, "an http or https URL"))
    }
}

fn database_url(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
    name: &str,
) -> Result<String, SettingError> {
    let url = settings.required(name)?;
    if url.starts_with("postgres://") || url.starts_with("postgresql://") {
        Ok(url)
    } else {
        Err(invalid(name, "a PostgreSQL URL"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(pairs: &[(&str, &str)]) -> Settings<impl Fn(&str) -> Option<String> + use<>> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        // The last value of a name wins, so a test overrides a complete configuration.
        Settings::new(move |name: &str| {
            pairs
                .iter()
                .rev()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        })
    }

    /// A file holding the service key, in a folder of this test process.
    fn key_file() -> String {
        let folder = std::env::temp_dir().join(format!("conductor-config-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("vault-key");
        std::fs::write(&path, "conductor-key\n").unwrap();
        path.display().to_string()
    }

    /// Every required setting, and `more`.
    fn complete(more: &[(&str, &str)]) -> Settings<impl Fn(&str) -> Option<String> + use<>> {
        let key = key_file();
        let mut pairs = vec![
            (DATABASE_URL, "postgres://db/x"),
            (VAULT_URL, "http://vault:8080"),
            (VAULT_KEY_FILE, key.as_str()),
        ];
        pairs.extend_from_slice(more);
        with(&pairs)
    }

    #[test]
    fn a_complete_configuration_is_read_with_its_defaults() {
        let config = ServeConfig::read(&complete(&[])).unwrap();
        assert_eq!(config.platform_address.port(), 8080);
        assert_eq!(config.internal_address.port(), 8081);
        assert_eq!(config.vault_key, "conductor-key");
        assert!(!format!("{config:?}").contains("conductor-key"));
    }

    #[test]
    fn vault_is_reached_at_an_http_url_with_a_key_from_a_file() {
        for url in ["vault:8080", "ftp://vault", "http://"] {
            assert_eq!(
                ServeConfig::read(&complete(&[(VAULT_URL, url)])).unwrap_err(),
                invalid(VAULT_URL, "an http or https URL"),
                "{url}"
            );
        }
        assert!(ServeConfig::read(&complete(&[(VAULT_KEY_FILE, "/nowhere/vault-key")])).is_err());
        let without_key = with(&[
            (DATABASE_URL, "postgres://db/x"),
            (VAULT_URL, "http://vault:8080"),
        ]);
        assert_eq!(
            ServeConfig::read(&without_key).unwrap_err(),
            SettingError::Missing(VAULT_KEY_FILE.to_owned())
        );
    }

    #[test]
    fn a_missing_or_invalid_value_is_refused() {
        assert_eq!(
            ServeConfig::read(&with(&[])).unwrap_err(),
            SettingError::Missing(DATABASE_URL.to_owned())
        );
        assert_eq!(
            ServeConfig::read(&with(&[(DATABASE_URL, "mysql://db")])).unwrap_err(),
            invalid(DATABASE_URL, "a PostgreSQL URL")
        );
        assert_eq!(
            ServeConfig::read(&complete(&[(PLATFORM_ADDRESS, "everywhere")])).unwrap_err(),
            invalid(PLATFORM_ADDRESS, "an address and port")
        );
        assert_eq!(
            migration_database_url(&with(&[])).unwrap_err(),
            SettingError::Missing(MIGRATION_DATABASE_URL.to_owned())
        );
    }
}
