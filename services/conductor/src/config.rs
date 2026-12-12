//! Conductor's configuration, read from the environment and checked before anything starts.

use std::net::SocketAddr;

const DATABASE_URL: &str = "XOR_CONDUCTOR_DATABASE_URL";
const MIGRATION_DATABASE_URL: &str = "XOR_CONDUCTOR_MIGRATION_DATABASE_URL";
const PLATFORM_ADDRESS: &str = "XOR_CONDUCTOR_PLATFORM_ADDRESS";
const INTERNAL_ADDRESS: &str = "XOR_CONDUCTOR_INTERNAL_ADDRESS";
const DEFAULT_PLATFORM_ADDRESS: &str = "0.0.0.0:8080";
const DEFAULT_INTERNAL_ADDRESS: &str = "0.0.0.0:8081";

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0} is not set")]
    Missing(&'static str),
    #[error("{0} is not an address and port")]
    InvalidAddress(&'static str),
    #[error("{0} is not a PostgreSQL URL")]
    InvalidUrl(&'static str),
}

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
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::read(|name| std::env::var(name).ok())
    }

    pub fn read(variable: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        Ok(Self {
            database_url: database_url(&variable, DATABASE_URL)?,
            platform_address: address(&variable, PLATFORM_ADDRESS, DEFAULT_PLATFORM_ADDRESS)?,
            internal_address: address(&variable, INTERNAL_ADDRESS, DEFAULT_INTERNAL_ADDRESS)?,
        })
    }
}

/// The URL `conductor migrate` connects with, as the role that owns the tables.
pub fn migration_database_url() -> Result<String, ConfigError> {
    database_url(&|name| std::env::var(name).ok(), MIGRATION_DATABASE_URL)
}

fn database_url(
    variable: &impl Fn(&str) -> Option<String>,
    name: &'static str,
) -> Result<String, ConfigError> {
    let url = variable(name).ok_or(ConfigError::Missing(name))?;
    if url.starts_with("postgres://") || url.starts_with("postgresql://") {
        Ok(url)
    } else {
        Err(ConfigError::InvalidUrl(name))
    }
}

fn address(
    variable: &impl Fn(&str) -> Option<String>,
    name: &'static str,
    default: &str,
) -> Result<SocketAddr, ConfigError> {
    variable(name)
        .unwrap_or_else(|| default.to_owned())
        .parse()
        .map_err(|_| ConfigError::InvalidAddress(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
        }
    }

    #[test]
    fn a_complete_configuration_is_read_with_its_defaults() {
        let config = ServeConfig::read(with(&[(DATABASE_URL, "postgres://db/x")])).unwrap();
        assert_eq!(config.platform_address.port(), 8080);
        assert_eq!(config.internal_address.port(), 8081);
    }

    #[test]
    fn a_missing_or_invalid_value_is_refused() {
        assert!(matches!(
            ServeConfig::read(with(&[])),
            Err(ConfigError::Missing(DATABASE_URL))
        ));
        assert!(matches!(
            ServeConfig::read(with(&[(DATABASE_URL, "mysql://db")])),
            Err(ConfigError::InvalidUrl(_))
        ));
        assert!(matches!(
            ServeConfig::read(with(&[
                (DATABASE_URL, "postgres://db/x"),
                (PLATFORM_ADDRESS, "everywhere")
            ])),
            Err(ConfigError::InvalidAddress(_))
        ));
    }
}
