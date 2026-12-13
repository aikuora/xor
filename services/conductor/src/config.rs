//! Conductor's configuration, read from the environment and checked before anything starts.

use std::net::SocketAddr;

use ::config::{SettingError, Settings, every_interface, invalid};

const DATABASE_URL: &str = "XOR_CONDUCTOR_DATABASE_URL";
const MIGRATION_DATABASE_URL: &str = "XOR_CONDUCTOR_MIGRATION_DATABASE_URL";
const PLATFORM_ADDRESS: &str = "XOR_CONDUCTOR_PLATFORM_ADDRESS";
const INTERNAL_ADDRESS: &str = "XOR_CONDUCTOR_INTERNAL_ADDRESS";
const DEFAULT_PLATFORM_ADDRESS: SocketAddr = every_interface(8080);
const DEFAULT_INTERNAL_ADDRESS: SocketAddr = every_interface(8081);

/// What `conductor serve` needs.
#[derive(Debug)]
pub struct ServeConfig {
    /// Connects as the application role, which owns nothing and cannot bypass row-level security.
    pub database_url: String,
    /// Where the platform API listens: apps and people.
    pub platform_address: SocketAddr,
    /// Where the internal APIs listen: only the platform's own units reach it.
    pub internal_address: SocketAddr,
}

impl ServeConfig {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        Ok(Self {
            database_url: database_url(settings, DATABASE_URL)?,
            platform_address: settings.address(PLATFORM_ADDRESS, DEFAULT_PLATFORM_ADDRESS)?,
            internal_address: settings.address(INTERNAL_ADDRESS, DEFAULT_INTERNAL_ADDRESS)?,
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

    fn with(pairs: &[(&str, &str)]) -> Settings<impl Fn(&str) -> Option<String>> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Settings::new(move |name: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        })
    }

    #[test]
    fn a_complete_configuration_is_read_with_its_defaults() {
        let config = ServeConfig::read(&with(&[(DATABASE_URL, "postgres://db/x")])).unwrap();
        assert_eq!(config.platform_address.port(), 8080);
        assert_eq!(config.internal_address.port(), 8081);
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
            ServeConfig::read(&with(&[
                (DATABASE_URL, "postgres://db/x"),
                (PLATFORM_ADDRESS, "everywhere")
            ]))
            .unwrap_err(),
            invalid(PLATFORM_ADDRESS, "an address and port")
        );
        assert_eq!(
            migration_database_url(&with(&[])).unwrap_err(),
            SettingError::Missing(MIGRATION_DATABASE_URL.to_owned())
        );
    }
}
