//! A unit's settings, read from the environment at start into typed values, so the unit exits
//! with an error before listening when any is missing or invalid.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use serde::de::DeserializeOwned;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingError {
    #[error("{0} is not set")]
    Missing(String),
    #[error("{name} must be {expected}")]
    Invalid {
        name: String,
        expected: &'static str,
    },
}

/// Where settings are read from: the process's environment, or any lookup in tests.
pub struct Settings<F> {
    lookup: F,
}

/// The process's environment.
#[must_use]
pub fn environment() -> Settings<impl Fn(&str) -> Option<String>> {
    Settings::new(|name: &str| std::env::var(name).ok())
}

impl<F: Fn(&str) -> Option<String>> Settings<F> {
    pub fn new(lookup: F) -> Self {
        Self { lookup }
    }

    /// The setting `name`.
    ///
    /// # Errors
    ///
    /// When it is not set.
    pub fn required(&self, name: &str) -> Result<String, SettingError> {
        (self.lookup)(name).ok_or_else(|| SettingError::Missing(name.to_owned()))
    }

    /// The address and port in `name`, or `default` when it is not set.
    ///
    /// # Errors
    ///
    /// When it is set to something else than an address and port.
    pub fn address(&self, name: &str, default: SocketAddr) -> Result<SocketAddr, SettingError> {
        match (self.lookup)(name) {
            None => Ok(default),
            Some(text) => text
                .parse()
                .map_err(|_| invalid(name, "an address and port")),
        }
    }

    /// The JSON in `name`, read as `T`; `expected` says what it must be.
    ///
    /// # Errors
    ///
    /// When it is not set or is not JSON of the type `T`.
    pub fn json<T: DeserializeOwned>(
        &self,
        name: &str,
        expected: &'static str,
    ) -> Result<T, SettingError> {
        serde_json::from_str(&self.required(name)?).map_err(|_| invalid(name, expected))
    }
}

/// `port` on every interface, the default address a unit listens on in its container.
#[must_use]
pub const fn every_interface(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port)
}

/// The error of a setting that is not what it must be.
#[must_use]
pub fn invalid(name: &str, expected: &'static str) -> SettingError {
    SettingError::Invalid {
        name: name.to_owned(),
        expected,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    const DEFAULT: SocketAddr =
        SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED), 8080);

    fn settings(pairs: &[(&str, &str)]) -> Settings<impl Fn(&str) -> Option<String>> {
        let pairs: BTreeMap<String, String> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Settings::new(move |name: &str| pairs.get(name).cloned())
    }

    #[test]
    fn reads_what_is_set() {
        let read = settings(&[
            ("A", "x"),
            ("ADDRESS", "127.0.0.1:9"),
            ("MAP", r#"{"k":"v"}"#),
        ]);
        assert_eq!(read.required("A").unwrap(), "x");
        assert_eq!(read.address("ADDRESS", DEFAULT).unwrap().port(), 9);
        let map: BTreeMap<String, String> = read.json("MAP", "a map").unwrap();
        assert_eq!(map["k"], "v");
    }

    #[test]
    fn an_unset_address_takes_its_default() {
        assert_eq!(settings(&[]).address("ADDRESS", DEFAULT).unwrap(), DEFAULT);
    }

    #[test]
    fn refuses_what_is_missing_or_invalid() {
        let read = settings(&[("ADDRESS", "nowhere"), ("MAP", "[")]);
        assert_eq!(
            read.required("A"),
            Err(SettingError::Missing("A".to_owned()))
        );
        assert!(read.address("ADDRESS", DEFAULT).is_err());
        assert!(
            read.json::<BTreeMap<String, String>>("MAP", "a map")
                .is_err()
        );
    }
}
