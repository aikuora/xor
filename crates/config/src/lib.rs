//! A unit's settings, read from the environment at start into typed values, so the unit exits
//! with an error before listening when any is missing or invalid.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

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

    /// The setting `name`, or `None` when it is not set or set to nothing, as Compose sets an
    /// optional variable no one gave.
    pub fn optional(&self, name: &str) -> Option<String> {
        (self.lookup)(name).filter(|value| !value.is_empty())
    }

    /// The secret in the file whose path `name` holds, without the line break that ends it, so a
    /// secret is never in the environment itself, where any process of the container reads it.
    ///
    /// # Errors
    ///
    /// When it is not set, or the file cannot be read or holds nothing.
    pub fn secret_file(&self, name: &str) -> Result<String, SettingError> {
        let path = self.required(name)?;
        let text = std::fs::read_to_string(path)
            .map_err(|_| invalid(name, "the path of a readable file"))?;
        let secret = text.trim_end_matches(['\n', '\r']);
        if secret.is_empty() {
            return Err(invalid(name, "the path of a file holding a secret"));
        }
        Ok(secret.to_owned())
    }

    /// The path in `name` of a file that exists, such as a certificate, which the unit reads
    /// once at start.
    ///
    /// # Errors
    ///
    /// When it is not set, or names no file.
    pub fn file(&self, name: &str) -> Result<PathBuf, SettingError> {
        let path = PathBuf::from(self.required(name)?);
        if path.is_file() {
            Ok(path)
        } else {
            Err(invalid(name, "the path of a file that exists"))
        }
    }

    /// Where a server's certificate chain and its private key are, in `certificate` and `key`.
    ///
    /// # Errors
    ///
    /// When either is not set, or names no file.
    pub fn server_files(&self, certificate: &str, key: &str) -> Result<ServerFiles, SettingError> {
        Ok(ServerFiles {
            certificate: self.file(certificate)?,
            key: self.file(key)?,
        })
    }

    /// The base URL in `name` of another of the platform's units: https, which its client
    /// reaches over TLS trusting only the installation's authority, or http only on the loopback,
    /// where tests serve in-process fakes.
    ///
    /// # Errors
    ///
    /// When it is not set, has no host, or is not https and not on the loopback.
    pub fn internal_url(&self, name: &str) -> Result<String, SettingError> {
        let text = self.required(name)?;
        let refused = || invalid(name, INTERNAL_URL);
        let url = link::Url::parse(&text).map_err(|_| refused())?;
        let reached = match url.scheme() {
            "https" => true,
            "http" => link::on_loopback(&url),
            _ => false,
        };
        (reached && url.has_host())
            .then_some(text)
            .ok_or_else(refused)
    }

    /// The PostgreSQL connection URL in `name`, which verifies the server's certificate for its
    /// name against the authority it names, unless it is on the loopback.
    ///
    /// # Errors
    ///
    /// When it is not set, its scheme is not `postgres` or `postgresql`, or it names another host
    /// than the loopback without `sslmode=verify-full` and an `sslrootcert`.
    pub fn postgres_url(&self, name: &str) -> Result<String, SettingError> {
        let text = self.required(name)?;
        let url = link::Url::parse(&text).map_err(|_| invalid(name, POSTGRES_URL))?;
        if !matches!(url.scheme(), "postgres" | "postgresql") {
            return Err(invalid(name, POSTGRES_URL));
        }
        let setting = |key: &str| {
            url.query_pairs()
                .find(|(named, _)| named == key)
                .map(|(_, value)| value.into_owned())
        };
        let verified = setting("sslmode").as_deref() == Some("verify-full")
            && setting("sslrootcert").is_some_and(|path| !path.is_empty());
        if verified || link::on_loopback(&url) {
            Ok(text)
        } else {
            Err(invalid(name, POSTGRES_TLS))
        }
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

    /// The secret file `name` names, read with `read`; `expected` says what it must hold.
    ///
    /// # Errors
    ///
    /// When it is not set or cannot be read, or `read` refuses what it holds, nothing included.
    pub fn secret_file_of<T, E>(
        &self,
        name: &str,
        expected: &'static str,
        read: impl FnOnce(&str) -> Result<T, E>,
    ) -> Result<T, SettingError> {
        let text = std::fs::read_to_string(self.required(name)?)
            .map_err(|_| invalid(name, "the path of a readable file"))?;
        read(text.trim_end_matches(['\n', '\r'])).map_err(|_| invalid(name, expected))
    }

    /// The duration in `name`, a whole number of seconds, minutes, hours or days such as `90s`,
    /// `30m`, `12h` or `30d`, in seconds; `None` when it is not set or set to nothing. `expected` says what it
    /// must be, its bounds included, which the caller checks.
    ///
    /// # Errors
    ///
    /// When it is set to something else, or to more seconds than a `u32` holds.
    pub fn seconds(&self, name: &str, expected: &'static str) -> Result<Option<u32>, SettingError> {
        let Some(text) = self.optional(name) else {
            return Ok(None);
        };
        let refused = || invalid(name, expected);
        let unit = text.chars().last().ok_or_else(refused)?;
        let (_, per) = SECONDS_PER
            .iter()
            .find(|(named, _)| *named == unit)
            .ok_or_else(refused)?;
        let count: u32 = text[..text.len() - unit.len_utf8()]
            .parse()
            .map_err(|_| refused())?;
        count.checked_mul(*per).map(Some).ok_or_else(refused)
    }
}

/// Where a server's certificate chain and its private key are, both in PEM, which it serves TLS
/// with; it reads them once at start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerFiles {
    pub certificate: PathBuf,
    pub key: PathBuf,
}

/// What another unit's base URL must be.
const INTERNAL_URL: &str = "an https URL, or an http one on the loopback";
const POSTGRES_URL: &str = "a PostgreSQL URL";
/// What a database's address must be off the loopback, as PostgreSQL's own clients name it.
const POSTGRES_TLS: &str = "a PostgreSQL URL with sslmode=verify-full and the authority as sslrootcert, unless on the loopback";

/// The seconds in each unit a duration may be written in.
const SECONDS_PER: [(char, u32); 4] = [('s', 1), ('m', 60), ('h', 3600), ('d', 86_400)];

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
    fn an_optional_setting_set_to_nothing_is_not_set() {
        let read = settings(&[("A", "x"), ("EMPTY", "")]);
        assert_eq!(read.optional("A").as_deref(), Some("x"));
        assert_eq!(read.optional("EMPTY"), None);
        assert_eq!(read.optional("UNSET"), None);
    }

    #[test]
    fn a_secret_is_read_from_its_file_without_its_line_break() {
        let folder = std::env::temp_dir().join(format!("config-tests-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (full, empty) = (folder.join("key"), folder.join("empty"));
        std::fs::write(&full, "a-key\n").unwrap();
        std::fs::write(&empty, "\n").unwrap();
        let path = |file: &std::path::Path| file.display().to_string();
        let missing = folder.join("missing");
        let (full, empty, missing) = (path(&full), path(&empty), path(&missing));
        let pairs = [
            ("KEY", full.as_str()),
            ("EMPTY", empty.as_str()),
            ("MISSING", missing.as_str()),
        ];
        let read = settings(&pairs);
        assert_eq!(read.secret_file("KEY").unwrap(), "a-key");
        assert!(read.secret_file("EMPTY").is_err());
        assert!(read.secret_file("MISSING").is_err());
        assert_eq!(
            read.secret_file("UNSET"),
            Err(SettingError::Missing("UNSET".to_owned()))
        );
    }

    #[test]
    fn a_postgres_url_names_its_scheme() {
        let read = settings(&[
            ("SHORT", "postgres://127.0.0.1/x"),
            ("LONG", "postgresql://localhost/x"),
            ("OTHER", "mysql://127.0.0.1/x"),
            ("BARE", "postgres"),
        ]);
        assert_eq!(
            read.postgres_url("SHORT").unwrap(),
            "postgres://127.0.0.1/x"
        );
        assert_eq!(
            read.postgres_url("LONG").unwrap(),
            "postgresql://localhost/x"
        );
        for name in ["OTHER", "BARE"] {
            assert_eq!(read.postgres_url(name), Err(invalid(name, POSTGRES_URL)));
        }
        assert!(read.postgres_url("UNSET").is_err());
    }

    #[test]
    fn a_database_off_the_loopback_is_reached_only_verifying_its_certificate() {
        let verified = "postgres://xor@postgres:5432/x?sslmode=verify-full&sslrootcert=/run/ca.pem";
        assert_eq!(
            settings(&[("URL", verified)]).postgres_url("URL").unwrap(),
            verified
        );
        for refused in [
            "postgres://xor@postgres:5432/x",
            "postgres://xor@postgres:5432/x?sslmode=require&sslrootcert=/run/ca.pem",
            "postgres://xor@postgres:5432/x?sslmode=verify-ca&sslrootcert=/run/ca.pem",
            "postgres://xor@postgres:5432/x?sslmode=verify-full",
            "postgres://xor@postgres:5432/x?sslmode=verify-full&sslrootcert=",
            "postgres://xor@10.0.0.7:5432/x?sslmode=disable",
        ] {
            assert_eq!(
                settings(&[("URL", refused)]).postgres_url("URL"),
                Err(invalid("URL", POSTGRES_TLS)),
                "{refused}"
            );
        }
        let local = "postgres://xor@127.0.0.1:5432/x?sslmode=disable";
        assert_eq!(
            settings(&[("URL", local)]).postgres_url("URL").unwrap(),
            local
        );
    }

    #[test]
    fn another_units_address_is_https_or_http_only_on_the_loopback() {
        for taken in [
            "https://vault:8080",
            "https://conductor:8081/internal",
            "http://127.0.0.1:41234",
            "http://localhost:41234",
            "http://[::1]:41234",
        ] {
            let read = settings(&[("URL", taken)]).internal_url("URL");
            assert_eq!(read.as_deref(), Ok(taken), "{taken}");
        }
        for refused in [
            "http://vault:8080",
            "http://10.0.0.7:8080",
            "ftp://vault",
            "vault:8080",
            "https://",
        ] {
            assert_eq!(
                settings(&[("URL", refused)]).internal_url("URL"),
                Err(invalid("URL", INTERNAL_URL)),
                "{refused}"
            );
        }
    }

    #[test]
    fn a_file_setting_names_a_file_that_exists() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml");
        let pairs = [
            ("FILE", file),
            ("FOLDER", env!("CARGO_MANIFEST_DIR")),
            ("NONE", "/no/such/file"),
        ];
        let read = settings(&pairs);
        assert_eq!(read.file("FILE").unwrap(), PathBuf::from(file));
        for name in ["FOLDER", "NONE"] {
            assert_eq!(
                read.file(name),
                Err(invalid(name, "the path of a file that exists"))
            );
        }
        assert_eq!(
            read.file("UNSET"),
            Err(SettingError::Missing("UNSET".to_owned()))
        );
    }

    #[test]
    fn a_duration_is_whole_seconds_minutes_hours_or_days() {
        let pairs = [
            ("S", "90s"),
            ("M", "30m"),
            ("H", "12h"),
            ("D", "30d"),
            ("Z", "0s"),
            ("E", ""),
        ];
        let read = settings(&pairs);
        for (name, seconds) in [
            ("S", 90),
            ("M", 1800),
            ("H", 43_200),
            ("D", 2_592_000),
            ("Z", 0),
        ] {
            assert_eq!(
                read.seconds(name, "a duration"),
                Ok(Some(seconds)),
                "{name}"
            );
        }
        assert_eq!(read.seconds("E", "a duration"), Ok(None));
        assert_eq!(read.seconds("UNSET", "a duration"), Ok(None));
        for text in [
            "12",
            "h",
            "1.5h",
            "-1m",
            "1w",
            "99999999999h",
            "1193047h",
            "49711d",
            "5 s",
        ] {
            assert_eq!(
                settings(&[("D", text)]).seconds("D", "a duration"),
                Err(invalid("D", "a duration")),
                "{text}"
            );
        }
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
