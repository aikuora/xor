//! Egress's configuration, read from the environment and checked before it listens.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use ::config::{ServerFiles, SettingError, Settings, every_interface, invalid};
use protocol::RequestCheckers;

use crate::api::Caller;
use crate::models::{ANSWER_TIME, Addresses};
use crate::oidc::{Providers, Reach, providers as read_providers};

const ADDRESS: &str = "XOR_EGRESS_ADDRESS";
const CONDUCTOR_URL: &str = "XOR_EGRESS_CONDUCTOR_URL";
const CONDUCTOR_KEY_FILE: &str = "XOR_EGRESS_CONDUCTOR_KEY_FILE";
const OUTBOUND_KEY_FILE: &str = "XOR_EGRESS_OUTBOUND_KEY_FILE";
const VAULT_URL: &str = "XOR_EGRESS_VAULT_URL";
const VAULT_KEY_FILE: &str = "XOR_EGRESS_VAULT_KEY_FILE";
const CONNECTORS: &str = "XOR_EGRESS_CONNECTORS";
const PROVIDERS: &str = "XOR_EGRESS_PROVIDERS";
const MODEL_PROVIDERS: &str = "XOR_EGRESS_MODEL_PROVIDERS";
const MODEL_CALL_TIME: &str = "XOR_EGRESS_MODEL_CALL_TIME";
const TLS_CERT_FILE: &str = "XOR_EGRESS_TLS_CERT_FILE";
const TLS_KEY_FILE: &str = "XOR_EGRESS_TLS_KEY_FILE";
const CA_FILE: &str = "XOR_EGRESS_CA_FILE";
const REQUEST_KEYS_FILE: &str = "XOR_EGRESS_REQUEST_KEYS_FILE";
const REQUEST_KEYS: &str =
    "a file of one or two lines, each an Ed25519 public key's SubjectPublicKeyInfo, in base64";
const DEFAULT_ADDRESS: SocketAddr = every_interface(8080);
const OWN_KEY: &str =
    "the path of a file holding the key of conductor's pair with egress, which is no other pair's";
const EXPECTED: &str = "a JSON object of connector names to base URLs";
const PROVIDERS_EXPECTED: &str = "a JSON object of OIDC issuers, each to its base URL or to {\"base\", \"keys\"}, its base URL and the origin of its key set, each an http or https URL";
const MODEL_PROVIDERS_EXPECTED: &str = "a JSON object of model provider kinds, `anthropic` or `openai`, to base URLs, each an http or https URL without a query";
/// What the time to read a model's answer must be, the same as conductor's setting of it.
const MODEL_CALL_EXPECTED: &str =
    "a duration such as 90s or 10m, positive and at most 600s, conductor's own";

pub struct Config {
    pub address: SocketAddr,
    /// The certificate and key egress serves TLS with.
    pub tls: ServerFiles,
    /// The installation's authority, the only one trusted for `conductor` and `vault`.
    pub authority: PathBuf,
    /// `conductor`'s internal listener, where calls are recorded: an https URL.
    pub conductor_url: String,
    /// The key of egress's pair with `conductor`, which egress sends it, read from its file.
    pub conductor_key: String,
    /// `conductor`, the outbound requests' only caller, known by the key of its pair with egress,
    /// read from its file.
    pub caller: Caller,
    /// `vault`'s credential API: an https URL.
    pub vault_url: String,
    /// The service key egress sends `vault`, read from its file.
    pub vault_key: String,
    /// Each connector's external system, by its base URL.
    pub connectors: BTreeMap<String, String>,
    /// Each trusted OIDC provider, by the base URL egress reaches its issuer at, and the origin
    /// egress reaches its key set at when the operator placed it elsewhere; none when the setting
    /// is absent or empty.
    pub providers: Providers,
    /// Where each kind of model provider is reached: its official address, unless the setting
    /// replaces the whole table.
    pub model_providers: Addresses,
    /// How long a model's answer is read, from asking it: `ANSWER_TIME` unless the operator
    /// shortens it, in `conductor` too.
    pub model_call_time: Duration,
    /// The public keys of `conductor`'s request keys, which every signed request is checked with.
    pub requests: RequestCheckers,
}

impl Config {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        let connectors = connectors(settings)?;
        let (tls, authority) = tls(settings)?;
        let Keys {
            conductor_key,
            vault_key,
            caller,
            requests,
        } = keys(settings)?;
        Ok(Self {
            address: settings.address(ADDRESS, DEFAULT_ADDRESS)?,
            tls,
            authority,
            conductor_url: settings.internal_url(CONDUCTOR_URL)?,
            conductor_key,
            caller,
            vault_url: settings.internal_url(VAULT_URL)?,
            vault_key,
            connectors,
            providers: providers(settings)?,
            model_providers: model_providers(settings)?,
            model_call_time: model_call_time(settings)?,
            requests,
        })
    }
}

/// The certificate and key egress serves with, and the installation's authority.
fn tls(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<(ServerFiles, PathBuf), SettingError> {
    Ok((
        settings.server_files(TLS_CERT_FILE, TLS_KEY_FILE)?,
        settings.file(CA_FILE)?,
    ))
}

/// The connectors of `XOR_EGRESS_CONNECTORS`, at least one.
fn connectors(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<BTreeMap<String, String>, SettingError> {
    let connectors: BTreeMap<String, String> = settings.json(CONNECTORS, EXPECTED)?;
    if connectors.is_empty() {
        return Err(invalid(CONNECTORS, EXPECTED));
    }
    Ok(connectors)
}

/// The keys of egress's pairs, and the public keys it checks `conductor`'s requests with, each from
/// its file.
struct Keys {
    conductor_key: String,
    vault_key: String,
    caller: Caller,
    requests: RequestCheckers,
}

/// Egress's keys to `conductor` and to `vault`, `conductor` known by its key to egress, which is
/// neither of them, and the public keys of `conductor`'s requests.
fn keys(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Keys, SettingError> {
    let conductor_key = settings.secret_file(CONDUCTOR_KEY_FILE)?;
    let vault_key = settings.secret_file(VAULT_KEY_FILE)?;
    let outbound_key = settings.secret_file(OUTBOUND_KEY_FILE)?;
    let caller = Caller::new(&outbound_key, &[&conductor_key, &vault_key])
        .ok_or_else(|| invalid(OUTBOUND_KEY_FILE, OWN_KEY))?;
    Ok(Keys {
        conductor_key,
        vault_key,
        caller,
        requests: settings.secret_file_of(
            REQUEST_KEYS_FILE,
            REQUEST_KEYS,
            RequestCheckers::read,
        )?,
    })
}

/// The providers of `XOR_EGRESS_PROVIDERS`, none when it is not set or set to nothing.
fn providers(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Providers, SettingError> {
    if settings.optional(PROVIDERS).is_none() {
        return Ok(Providers::default());
    }
    let reaches: BTreeMap<String, Reach> = settings.json(PROVIDERS, PROVIDERS_EXPECTED)?;
    read_providers(&reaches).map_err(|_| invalid(PROVIDERS, PROVIDERS_EXPECTED))
}

/// The table of `XOR_EGRESS_MODEL_PROVIDERS`, or every kind's official address when it is not set
/// or set to nothing.
fn model_providers(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Addresses, SettingError> {
    if settings.optional(MODEL_PROVIDERS).is_none() {
        return Ok(Addresses::official());
    }
    let bases: BTreeMap<String, String> =
        settings.json(MODEL_PROVIDERS, MODEL_PROVIDERS_EXPECTED)?;
    Addresses::replaced(&bases).map_err(|_| invalid(MODEL_PROVIDERS, MODEL_PROVIDERS_EXPECTED))
}

/// How long a model's answer is read: positive, `ANSWER_TIME` at most and when unset.
fn model_call_time(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Duration, SettingError> {
    let Some(seconds) = settings.seconds(MODEL_CALL_TIME, MODEL_CALL_EXPECTED)? else {
        return Ok(ANSWER_TIME);
    };
    let time = Duration::from_secs(u64::from(seconds));
    if seconds == 0 || time > ANSWER_TIME {
        return Err(invalid(MODEL_CALL_TIME, MODEL_CALL_EXPECTED));
    }
    Ok(time)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file holding the service key, in a folder of this test process, one per call so tests
    /// that run at once never read a file another is writing.
    fn key_file(key: &str) -> String {
        file("key", &format!("{key}\n"))
    }

    /// A file of this test process holding `text`.
    fn file_of(text: &str) -> String {
        file("file", text)
    }

    /// A file named after `name` holding `text`, one per call.
    fn file(name: &str, text: &str) -> String {
        static WRITTEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let folder = std::env::temp_dir().join(format!("egress-config-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let count = WRITTEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = folder.join(format!("{name}-{count}"));
        std::fs::write(&path, text).unwrap();
        path.display().to_string()
    }

    /// RFC 8037's example Ed25519 public key, appendix A.1, as its `SubjectPublicKeyInfo` in
    /// base64: a published test vector.
    const EXAMPLE_PUBLIC_KEY: &str = "MCowBQYDK2VwAyEA11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=";

    fn complete() -> Vec<(&'static str, String)> {
        vec![
            (CONDUCTOR_URL, "https://conductor:8081".to_owned()),
            (CONDUCTOR_KEY_FILE, key_file("record-key")),
            (OUTBOUND_KEY_FILE, key_file("outbound-key")),
            (VAULT_URL, "https://vault:8080".to_owned()),
            (CONNECTORS, r#"{"notes": "http://notes:8080"}"#.to_owned()),
            (VAULT_KEY_FILE, key_file("egress-key")),
            (TLS_CERT_FILE, file("egress.pem", "a certificate")),
            (TLS_KEY_FILE, file("egress.key", "a key")),
            (CA_FILE, file("ca.pem", "the authority")),
            (
                REQUEST_KEYS_FILE,
                file_of(&format!("{EXAMPLE_PUBLIC_KEY}\n")),
            ),
        ]
    }

    #[test]
    fn egress_refuses_to_start_without_one_or_two_request_public_keys() {
        let two = file_of(&format!("{EXAMPLE_PUBLIC_KEY}\n{EXAMPLE_PUBLIC_KEY}\n"));
        assert!(read(with(REQUEST_KEYS_FILE, &two)).is_ok());
        let private = "MC4CAQAwBQYDK2VwBCIEIJ1hsZ3v/VpguoRK9JLsLMREScVpezJpGXA7rAMcrn9g";
        for refused in [
            file_of(&[EXAMPLE_PUBLIC_KEY; 3].join("\n")),
            file_of(private),
            file_of("\n"),
        ] {
            assert_eq!(
                read(with(REQUEST_KEYS_FILE, &refused)).err(),
                Some(invalid(REQUEST_KEYS_FILE, REQUEST_KEYS))
            );
        }
        assert!(read(with(REQUEST_KEYS_FILE, "/nowhere/request-public-keys")).is_err());
        let mut unset = complete();
        unset.retain(|(name, _)| *name != REQUEST_KEYS_FILE);
        assert_eq!(
            read(unset).err(),
            Some(SettingError::Missing(REQUEST_KEYS_FILE.to_owned()))
        );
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
        assert_eq!(config.conductor_key, "record-key");
        assert_eq!(config.providers, Providers::default());
        assert!(
            config
                .tls
                .certificate
                .display()
                .to_string()
                .contains("egress.pem")
        );
        assert!(config.tls.key.display().to_string().contains("egress.key"));
        assert!(config.authority.display().to_string().contains("ca.pem"));
    }

    #[test]
    fn conductor_and_vault_are_reached_over_https_unless_on_the_loopback() {
        let local = read(with(CONDUCTOR_URL, "http://127.0.0.1:41234")).unwrap();
        assert_eq!(local.conductor_url, "http://127.0.0.1:41234");
        for (name, refused) in [
            (CONDUCTOR_URL, "http://conductor:8081"),
            (VAULT_URL, "http://vault:8080"),
            (VAULT_URL, "vault:8080"),
        ] {
            assert_eq!(
                read(with(name, refused)).err(),
                Some(invalid(
                    name,
                    "an https URL, or an http one on the loopback"
                )),
                "{refused}"
            );
        }
    }

    #[test]
    fn providers_are_optional_and_checked() {
        for absent in ["", "{}"] {
            assert_eq!(
                read(with(PROVIDERS, absent)).unwrap().providers,
                Providers::default()
            );
        }
        let bases = r#"{
            "http://localhost:5556/dex": "http://dex:5556",
            "https://accounts.google.com": {
                "base": "https://accounts.google.com",
                "keys": "https://www.googleapis.com"
            }
        }"#;
        let providers = read(with(PROVIDERS, bases)).unwrap().providers;
        let keys: Vec<Option<&str>> = providers.iter().map(|provider| provider.keys()).collect();
        assert_eq!(keys, [None, Some("https://www.googleapis.com/")]);
        for refused in [
            "[]",
            r#"{"accounts.example": "http://idp"}"#,
            r#"{"https://accounts.example": "file:///etc"}"#,
            r#"{"https://accounts.example": 1}"#,
            r#"{"https://accounts.example": {"base": "http://idp"}}"#,
            r#"{"https://accounts.example": {"keys": "https://keys.example"}}"#,
            r#"{"https://accounts.example": {"base": "http://idp", "keys": "https://keys.example/certs"}}"#,
            r#"{"https://accounts.example": {"base": "http://idp", "keys": "https://keys.example", "token": "https://token.example"}}"#,
        ] {
            assert!(read(with(PROVIDERS, refused)).is_err(), "{refused}");
        }
    }

    #[test]
    fn model_providers_are_official_unless_replaced_and_checked_at_start() {
        assert_eq!(
            read(complete()).unwrap().model_providers,
            Addresses::official()
        );
        let replaced = read(with(
            MODEL_PROVIDERS,
            r#"{"openai": "http://model:8080/v1"}"#,
        ))
        .unwrap()
        .model_providers;
        assert_eq!(
            replaced.of(protocol::ProviderKind::Openai),
            Some("http://model:8080/v1")
        );
        assert_eq!(replaced.of(protocol::ProviderKind::Anthropic), None);
        for refused in [
            "[]",
            r#"{"gemini": "https://model.example"}"#,
            r#"{"anthropic": "ftp://model"}"#,
            r#"{"anthropic": 1}"#,
        ] {
            assert!(read(with(MODEL_PROVIDERS, refused)).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_models_answer_is_read_for_a_positive_time_of_at_most_ten_minutes() {
        assert_eq!(read(complete()).unwrap().model_call_time, ANSWER_TIME);
        for (text, seconds) in [("30s", 30), ("10m", 600), ("", 600)] {
            let time = read(with(MODEL_CALL_TIME, text)).unwrap().model_call_time;
            assert_eq!(time, Duration::from_secs(seconds), "{text:?}");
        }
        for text in ["0s", "601s", "1h", "30", "soon"] {
            assert!(read(with(MODEL_CALL_TIME, text)).is_err(), "{text:?}");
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
        for name in [TLS_CERT_FILE, TLS_KEY_FILE, CA_FILE] {
            assert_eq!(
                read(with(name, "/nowhere/file")).err(),
                Some(invalid(name, "the path of a file that exists")),
                "{name}"
            );
        }
    }

    #[test]
    fn conductor_s_key_to_egress_is_no_key_egress_sends() {
        for own in ["record-key", "egress-key"] {
            assert_eq!(
                read(with(OUTBOUND_KEY_FILE, &key_file(own))).err(),
                Some(invalid(OUTBOUND_KEY_FILE, OWN_KEY)),
                "{own}"
            );
        }
        for name in [CONDUCTOR_KEY_FILE, OUTBOUND_KEY_FILE] {
            assert!(read(with(name, "/nowhere/key")).is_err(), "{name}");
        }
    }
}
