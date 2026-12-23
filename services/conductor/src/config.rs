//! Conductor's configuration, read from the environment and checked before anything starts.

mod team;

use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;

use ::config::{ServerFiles, SettingError, Settings, every_interface, invalid};
use protocol::RequestKeys;

use crate::callers::Callers;
use crate::events::Retention;
use crate::governance::ApprovalLifetime;
use crate::identity::{
    Address, Console, EngineKey, Governing, Lifetime, Signing, TokenKeys, TokenLifetime,
    read_clients,
};
use crate::record::ModelCallTime;
use crate::tenancy::{Issuers, Provider};

const DATABASE_URL: &str = "XOR_CONDUCTOR_DATABASE_URL";
const MIGRATION_DATABASE_URL: &str = "XOR_CONDUCTOR_MIGRATION_DATABASE_URL";
const PLATFORM_ADDRESS: &str = "XOR_CONDUCTOR_PLATFORM_ADDRESS";
const INTERNAL_ADDRESS: &str = "XOR_CONDUCTOR_INTERNAL_ADDRESS";
const VAULT_URL: &str = "XOR_CONDUCTOR_VAULT_URL";
const VAULT_KEY_FILE: &str = "XOR_CONDUCTOR_VAULT_KEY_FILE";
const EGRESS_URL: &str = "XOR_CONDUCTOR_EGRESS_URL";
const EGRESS_KEY_FILE: &str = "XOR_CONDUCTOR_EGRESS_KEY_FILE";
const SANDBOX_KEY_FILE: &str = "XOR_CONDUCTOR_SANDBOX_KEY_FILE";
const RECORD_KEY_FILE: &str = "XOR_CONDUCTOR_RECORD_KEY_FILE";
const PUBLIC_URL: &str = "XOR_CONDUCTOR_PUBLIC_URL";
const SESSION_LIFETIME: &str = "XOR_CONDUCTOR_SESSION_LIFETIME";
const CONSOLE_DIR: &str = "XOR_CONDUCTOR_CONSOLE_DIR";
const LOCAL_ISSUERS: &str = "XOR_CONDUCTOR_LOCAL_ISSUERS";
const MODEL_CALL_TIME: &str = "XOR_CONDUCTOR_MODEL_CALL_TIME";
const TOKEN_KEYS_FILE: &str = "XOR_CONDUCTOR_TOKEN_KEYS_FILE";
const TOKEN_LIFETIME: &str = "XOR_CONDUCTOR_TOKEN_LIFETIME";
const GOVERNANCE_CLIENTS: &str = "XOR_CONDUCTOR_GOVERNANCE_CLIENTS";
const GOVERNANCE_TOKEN_LIFETIME: &str = "XOR_CONDUCTOR_GOVERNANCE_TOKEN_LIFETIME";
const REQUEST_KEYS_FILE: &str = "XOR_CONDUCTOR_REQUEST_KEYS_FILE";
const APPROVAL_LIFETIME: &str = "XOR_CONDUCTOR_APPROVAL_LIFETIME";
const EVENTS_RETENTION: &str = "XOR_CONDUCTOR_EVENTS_RETENTION";
const TLS_CERT_FILE: &str = "XOR_CONDUCTOR_TLS_CERT_FILE";
const TLS_KEY_FILE: &str = "XOR_CONDUCTOR_TLS_KEY_FILE";
const CA_FILE: &str = "XOR_CONDUCTOR_CA_FILE";
/// What the platform's address must be: a browser keeps `__Host-` cookies, which are `Secure`, only
/// from https or from this machine.
const PUBLIC: &str = "the platform's https origin, or an http one on localhost, without a path";
const LIFETIME: &str = "a duration such as 90s, 30m or 12h, positive and at most 12h";
const TOKEN: &str = "a duration such as 90s, 15m or 1h, positive and at most 1h";
const APPROVAL: &str = "a duration such as 15m or 24h, positive and at most 168h";
const RETENTION: &str = "a duration such as 30d or 36h, at least 1d";
const CLIENTS: &str = "a JSON list of {\"id\", \"redirect_uris\", \"origins\"}: each id 1 to 64 of a-z, 0-9 and -, once; at least one redirect address, https or http on 127.0.0.1 or [::1], without a fragment; each origin https, or http on this machine, with nothing after its port";
const TOKEN_KEYS: &str =
    "a file of one or two lines, each an Ed25519 private key in PKCS#8, in base64";
/// What egress's time to read a model's answer must be, the same as egress's own setting.
const MODEL_CALL: &str = "a duration such as 90s or 10m, positive and at most 600s, egress's own";
const OWN_KEY: &str = "the path of a file holding a key of its own pair, not `sandbox`'s";
/// The one value that lets a project trust an `http://localhost` issuer.
const ALLOWED: &str = "true";
const HOSTS_ON_THIS_MACHINE: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];
const DEFAULT_PLATFORM_ADDRESS: SocketAddr = every_interface(8080);
const DEFAULT_INTERNAL_ADDRESS: SocketAddr = every_interface(8081);

/// What `conductor serve` needs.
pub struct ServeConfig {
    /// Connects as the application role, which owns nothing and cannot bypass row-level security.
    pub database_url: String,
    /// Where the platform API listens: apps and people.
    pub platform_address: SocketAddr,
    /// Where the internal APIs listen: only the platform's own units reach it, over TLS.
    pub internal_address: SocketAddr,
    /// `vault`'s credential API, an https URL.
    pub vault_url: String,
    /// The service key conductor sends `vault`, read from its file.
    pub vault_key: String,
    /// `egress`'s outbound requests API, the only way to the OIDC providers.
    pub egress_url: String,
    /// The key of conductor's pair with `egress`, which conductor sends it, read from its file.
    pub outbound_key: String,
    /// Where `console` is served, and how long its sessions last.
    pub console: Console,
    /// The folder of `console`'s built files; none is served without it.
    pub console_dir: Option<PathBuf>,
    /// The issuers a project may trust when it is made.
    pub issuers: Issuers,
    /// The team issuer and the engine's client id there, none on an engine run alone.
    pub team: Option<Provider>,
    /// The engine's own key, read from its file.
    pub engine: EngineKey,
    /// How long `egress` reads a model's answer, as its operator set it there too.
    pub model_calls: ModelCallTime,
    /// The keys platform tokens are signed with, read from their file, and how long each lasts.
    pub signing: Signing,
    /// The governance clients the installer registered, none when unset, and how long each
    /// governance token lasts.
    pub governing: Governing,
    /// The keys signed requests are signed with, read from their file: the first signs.
    pub requests: RequestKeys,
    /// How long an approval waits for its answer before it expires.
    pub approvals: ApprovalLifetime,
    /// How long the event feed keeps an event.
    pub retention: Retention,
    /// The internal listener's certificate, and the authority `vault` and `egress` are trusted for.
    pub tls: Tls,
    /// The internal APIs' callers, each known by the key of its pair with conductor, read from
    /// their files.
    pub callers: Callers,
}

/// The files of conductor's TLS, read once at start.
#[derive(Debug)]
pub struct Tls {
    /// The internal listener's certificate and key.
    pub internal: ServerFiles,
    /// The installation's authority, the only one trusted for `vault` and `egress`.
    pub authority: PathBuf,
}

/// Every setting but the keys, which are never shown.
impl fmt::Debug for ServeConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ServeConfig")
            .field("platform_address", &self.platform_address)
            .field("internal_address", &self.internal_address)
            .field("vault_url", &self.vault_url)
            .field("egress_url", &self.egress_url)
            .field("console", &self.console)
            .field("console_dir", &self.console_dir)
            .field("issuers", &self.issuers)
            .field("team", &self.team)
            .field("model_calls", &self.model_calls)
            .field("token_lifetime", &self.signing.lifetime)
            .field("governing", &self.governing)
            .field("approvals", &self.approvals)
            .field("retention", &self.retention)
            .field("tls", &self.tls)
            .finish_non_exhaustive()
    }
}

impl ServeConfig {
    pub fn read(
        settings: &Settings<impl Fn(&str) -> Option<String>>,
    ) -> Result<Self, SettingError> {
        let (platform_address, internal_address) = addresses(settings)?;
        let database_url = settings.postgres_url(DATABASE_URL)?;
        let ((vault_url, vault_key), (egress_url, outbound_key)) = units(settings)?;
        let (signing, requests) = signing_keys(settings)?;
        let (tls, callers) = internal(settings)?;
        let (console, governing) = governors(settings)?;
        let (approvals, retention) = waits(settings)?;
        let (issuers, team, engine) = trusted(settings)?;
        Ok(Self {
            database_url,
            platform_address,
            internal_address,
            vault_url,
            vault_key,
            egress_url,
            outbound_key,
            console,
            console_dir: settings.optional(CONSOLE_DIR).map(PathBuf::from),
            issuers,
            team,
            engine,
            model_calls: model_calls(settings)?,
            signing,
            governing,
            requests,
            approvals,
            retention,
            tls,
            callers,
        })
    }
}

/// The internal listener's TLS files, and the callers it answers.
fn internal(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<(Tls, Callers), SettingError> {
    Ok((tls(settings)?, callers(settings)?))
}

/// `sandbox`'s and `egress`'s keys to conductor, each from its file, never the same.
fn callers(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Callers, SettingError> {
    let sandbox = settings.secret_file(SANDBOX_KEY_FILE)?;
    let egress = settings.secret_file(RECORD_KEY_FILE)?;
    Callers::new(&sandbox, &egress).ok_or_else(|| invalid(RECORD_KEY_FILE, OWN_KEY))
}

/// Where the platform API and the internal APIs listen.
fn addresses(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<(SocketAddr, SocketAddr), SettingError> {
    Ok((
        settings.address(PLATFORM_ADDRESS, DEFAULT_PLATFORM_ADDRESS)?,
        settings.address(INTERNAL_ADDRESS, DEFAULT_INTERNAL_ADDRESS)?,
    ))
}

/// Where `vault` and `egress` are reached, each with the key of conductor's pair with it.
type Units = ((String, String), (String, String));

/// Where `vault` and then `egress` are reached, and the key conductor reaches each with, read from
/// its file.
fn units(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Units, SettingError> {
    Ok((
        (
            settings.internal_url(VAULT_URL)?,
            settings.secret_file(VAULT_KEY_FILE)?,
        ),
        (
            settings.internal_url(EGRESS_URL)?,
            settings.secret_file(EGRESS_KEY_FILE)?,
        ),
    ))
}

/// The internal listener's certificate and key, and the installation's authority.
fn tls(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Tls, SettingError> {
    Ok(Tls {
        internal: settings.server_files(TLS_CERT_FILE, TLS_KEY_FILE)?,
        authority: settings.file(CA_FILE)?,
    })
}

/// The URL `conductor install` connects with, as the application role.
pub fn application_database_url(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<String, SettingError> {
    settings.postgres_url(DATABASE_URL)
}

/// The URL `conductor migrate` connects with, as the role that owns the tables.
pub fn migration_database_url(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<String, SettingError> {
    settings.postgres_url(MIGRATION_DATABASE_URL)
}

/// Whether a browser keeps `Secure` cookies from `url`: https, or http on this machine.
fn secure(url: &link::Url) -> bool {
    let local = url
        .host_str()
        .is_some_and(|host| HOSTS_ON_THIS_MACHINE.contains(&host));
    url.has_host() && (url.scheme() == "https" || (url.scheme() == "http" && local))
}

/// Whether `url` is an origin alone: no path, query, fragment or credentials.
fn bare(url: &link::Url) -> bool {
    url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none()
        && url.username().is_empty()
        && url.password().is_none()
}

/// The platform's address as a browser reaches it: an origin, https unless it is on this machine.
fn public_url(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Address, SettingError> {
    let refused = || invalid(PUBLIC_URL, PUBLIC);
    let url = link::Url::parse(&settings.required(PUBLIC_URL)?).map_err(|_| refused())?;
    if secure(&url) && bare(&url) {
        Ok(Address::new(url.origin().ascii_serialization()))
    } else {
        Err(refused())
    }
}

/// Where `console` is served, and how long its sessions last.
fn console(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Console, SettingError> {
    Ok(Console {
        address: public_url(settings)?,
        lifetime: lifetime(settings)?,
    })
}

/// How long a console session lasts: a number of seconds, minutes or hours, 12 hours when unset.
fn lifetime(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Lifetime, SettingError> {
    match settings.seconds(SESSION_LIFETIME, LIFETIME)? {
        None => Ok(Lifetime::default()),
        Some(seconds) => Lifetime::new(seconds).ok_or_else(|| invalid(SESSION_LIFETIME, LIFETIME)),
    }
}

/// How long `egress` reads a model's answer, 600 seconds when unset.
fn model_calls(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<ModelCallTime, SettingError> {
    match settings.seconds(MODEL_CALL_TIME, MODEL_CALL)? {
        None => Ok(ModelCallTime::default()),
        Some(seconds) => {
            ModelCallTime::new(seconds).ok_or_else(|| invalid(MODEL_CALL_TIME, MODEL_CALL))
        }
    }
}

/// The keys platform tokens are signed with, from their file, which must hold one or two; and how
/// long each token lasts, 15 minutes when unset.
fn signing(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Signing, SettingError> {
    let text = settings.secret_file(TOKEN_KEYS_FILE)?;
    let keys = TokenKeys::read(&text).map_err(|_| invalid(TOKEN_KEYS_FILE, TOKEN_KEYS))?;
    let lifetime = match settings.seconds(TOKEN_LIFETIME, TOKEN)? {
        None => TokenLifetime::default(),
        Some(seconds) => {
            TokenLifetime::new(seconds).ok_or_else(|| invalid(TOKEN_LIFETIME, TOKEN))?
        }
    };
    Ok(Signing { keys, lifetime })
}

/// How a project admin governs: in console, and through the governance clients.
fn governors(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<(Console, Governing), SettingError> {
    Ok((console(settings)?, governing(settings)?))
}

/// The governance clients the installer lists, none when unset, and how long each governance token
/// lasts, 15 minutes when unset.
fn governing(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Governing, SettingError> {
    let clients = match settings.optional(GOVERNANCE_CLIENTS) {
        None => crate::identity::Clients::default(),
        Some(text) => read_clients(&text).map_err(|_| invalid(GOVERNANCE_CLIENTS, CLIENTS))?,
    };
    let lifetime = match settings.seconds(GOVERNANCE_TOKEN_LIFETIME, TOKEN)? {
        None => TokenLifetime::default(),
        Some(seconds) => {
            TokenLifetime::new(seconds).ok_or_else(|| invalid(GOVERNANCE_TOKEN_LIFETIME, TOKEN))?
        }
    };
    Ok(Governing { clients, lifetime })
}

/// The keys conductor signs platform tokens with, and those it signs requests with.
fn signing_keys(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<(Signing, RequestKeys), SettingError> {
    Ok((signing(settings)?, request_keys(settings)?))
}

/// The keys signed requests are signed with, from their file, which must hold one or two, in the
/// token keys' form.
fn request_keys(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<RequestKeys, SettingError> {
    let text = settings.secret_file(REQUEST_KEYS_FILE)?;
    RequestKeys::read(&text).map_err(|_| invalid(REQUEST_KEYS_FILE, TOKEN_KEYS))
}

/// How long an approval waits for its answer, 24 hours when unset.
fn approvals(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<ApprovalLifetime, SettingError> {
    match settings.seconds(APPROVAL_LIFETIME, APPROVAL)? {
        None => Ok(ApprovalLifetime::default()),
        Some(seconds) => {
            ApprovalLifetime::new(seconds).ok_or_else(|| invalid(APPROVAL_LIFETIME, APPROVAL))
        }
    }
}

/// How long an approval waits for its answer, and how long the event feed keeps an event.
fn waits(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<(ApprovalLifetime, Retention), SettingError> {
    Ok((approvals(settings)?, retention(settings)?))
}

/// How long the event feed keeps an event, 30 days when unset.
fn retention(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<Retention, SettingError> {
    match settings.seconds(EVENTS_RETENTION, RETENTION)? {
        None => Ok(Retention::default()),
        Some(seconds) => {
            Retention::new(seconds).ok_or_else(|| invalid(EVENTS_RETENTION, RETENTION))
        }
    }
}

/// The issuers a project may trust, the team issuer, and the engine's own key, which signs in there.
fn trusted(
    settings: &Settings<impl Fn(&str) -> Option<String>>,
) -> Result<(Issuers, Option<Provider>, EngineKey), SettingError> {
    let issuers = issuers(settings)?;
    let team = team::team_issuer(settings, issuers)?;
    Ok((issuers, team, team::engine_key(settings)?))
}

/// Local issuers only when the operator of a platform on one machine sets `true`.
fn issuers(settings: &Settings<impl Fn(&str) -> Option<String>>) -> Result<Issuers, SettingError> {
    match settings.optional(LOCAL_ISSUERS).as_deref() {
        None => Ok(Issuers::Https),
        Some(ALLOWED) => Ok(Issuers::Local),
        Some(_) => Err(invalid(LOCAL_ISSUERS, "`true`, or unset")),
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

    /// RFC 8037's example Ed25519 key, appendix A.1, in PKCS#8 and base64: a published test
    /// vector, which signs nothing anywhere.
    const EXAMPLE_KEY: &str = "MC4CAQAwBQYDK2VwBCIEIJ1hsZ3v/VpguoRK9JLsLMREScVpezJpGXA7rAMcrn9g";

    /// A file named `name` holding `text`, in a folder of this test process.
    fn file(name: &str, text: &str) -> String {
        let folder = std::env::temp_dir().join(format!("conductor-config-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join(name);
        std::fs::write(&path, text).unwrap();
        path.display().to_string()
    }

    /// A file holding the service key.
    fn key_file() -> String {
        file("vault-key", "conductor-key\n")
    }

    /// A database reached verifying its certificate against the installation's authority.
    const DATABASE: &str = "postgres://xor@db/x?sslmode=verify-full&sslrootcert=/run/secrets/ca";

    /// Every required setting, and `more`.
    fn complete(more: &[(&str, &str)]) -> Settings<impl Fn(&str) -> Option<String> + use<>> {
        let key = key_file();
        let token_keys = file("token-keys", &format!("{EXAMPLE_KEY}\n"));
        let (certificate, tls_key, authority) = (
            file("conductor.pem", "a certificate"),
            file("conductor.key", "a key"),
            file("ca.pem", "the authority"),
        );
        let outbound = file("outbound-key", "outbound-key\n");
        let sandbox = file("sandbox-key", "sandbox-key\n");
        let record = file("record-key", "record-key\n");
        let request_keys = file("request-keys", &format!("{EXAMPLE_KEY}\n"));
        let engine_key = file("engine-key", &format!("{EXAMPLE_KEY}\n"));
        let mut pairs = vec![
            (DATABASE_URL, DATABASE),
            (VAULT_URL, "https://vault:8080"),
            (VAULT_KEY_FILE, key.as_str()),
            (EGRESS_URL, "https://egress:8080"),
            (EGRESS_KEY_FILE, outbound.as_str()),
            (PUBLIC_URL, "https://xor.acme.example"),
            (TOKEN_KEYS_FILE, token_keys.as_str()),
            (TLS_CERT_FILE, certificate.as_str()),
            (TLS_KEY_FILE, tls_key.as_str()),
            (CA_FILE, authority.as_str()),
            (SANDBOX_KEY_FILE, sandbox.as_str()),
            (RECORD_KEY_FILE, record.as_str()),
            (REQUEST_KEYS_FILE, request_keys.as_str()),
            (team::ENGINE_KEY_FILE, engine_key.as_str()),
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
        assert_eq!(config.console.address.origin(), "https://xor.acme.example");
        assert_eq!(config.console.lifetime.seconds(), 43_200);
        assert_eq!(config.console_dir, None);
        assert_eq!(config.issuers, Issuers::Https);
        assert_eq!(config.egress_url, "https://egress:8080");
        assert!(config.tls.internal.certificate.ends_with("conductor.pem"));
        assert!(config.tls.internal.key.ends_with("conductor.key"));
        assert!(config.tls.authority.ends_with("ca.pem"));
        assert_eq!(config.model_calls.seconds(), 600);
        assert_eq!(config.signing.lifetime.seconds(), 900);
        assert_eq!(config.approvals.seconds(), 86_400);
        assert!(!format!("{config:?}").contains(EXAMPLE_KEY));
        assert_eq!(config.team, None);
    }

    #[test]
    fn the_team_issuer_is_an_issuer_a_project_may_trust_with_the_engines_client_id() {
        let named = |issuer: &str| format!(r#"{{"issuer": "{issuer}", "client_id": "xor"}}"#);
        let https = named("https://team.acme.example");
        let read = ServeConfig::read(&complete(&[(team::TEAM_ISSUER, https.as_str())])).unwrap();
        let team = read.team.unwrap();
        assert_eq!(
            (team.issuer.as_str(), team.client_id.as_str()),
            ("https://team.acme.example", "xor")
        );
        let local = named("http://localhost:5560");
        let allowed = [(team::TEAM_ISSUER, local.as_str()), (LOCAL_ISSUERS, "true")];
        assert!(
            ServeConfig::read(&complete(&allowed))
                .unwrap()
                .team
                .is_some()
        );
        let with_secret =
            r#"{"issuer": "https://team.acme.example", "client_id": "xor", "client_secret": "s"}"#;
        let no_client = r#"{"issuer": "https://team.acme.example", "client_id": ""}"#;
        for refused in [
            local.as_str(),
            with_secret,
            no_client,
            "https://team.acme.example",
        ] {
            assert!(
                matches!(
                    ServeConfig::read(&complete(&[(team::TEAM_ISSUER, refused)])),
                    Err(SettingError::Invalid { .. })
                ),
                "{refused}"
            );
        }
    }

    #[test]
    fn the_engine_key_file_holds_exactly_one_key() {
        let two = file("engine-keys", &format!("{EXAMPLE_KEY}\n{EXAMPLE_KEY}\n"));
        for path in [two.as_str(), key_file().as_str()] {
            assert!(
                matches!(
                    ServeConfig::read(&complete(&[(team::ENGINE_KEY_FILE, path)])),
                    Err(SettingError::Invalid { .. })
                ),
                "{path}"
            );
        }
    }

    #[test]
    fn events_are_kept_30_days_unless_set_to_at_least_a_day() {
        let kept = |text: &str| {
            ServeConfig::read(&complete(&[(EVENTS_RETENTION, text)]))
                .map(|config| config.retention.seconds())
        };
        assert_eq!(kept(""), Ok(2_592_000));
        assert_eq!(kept("1d"), Ok(86_400));
        assert_eq!(kept("36h"), Ok(129_600));
        for text in ["23h", "86399s", "0s", "30", "a month"] {
            let refused = invalid(EVENTS_RETENTION, RETENTION);
            assert_eq!(kept(text), Err(refused), "{text:?}");
        }
    }

    #[test]
    fn an_approval_waits_a_positive_duration_of_at_most_a_week() {
        for (text, seconds) in [
            ("15m", 900),
            ("24h", 86_400),
            ("168h", 604_800),
            ("", 86_400),
        ] {
            let config = ServeConfig::read(&complete(&[(APPROVAL_LIFETIME, text)])).unwrap();
            assert_eq!(config.approvals.seconds(), seconds, "{text:?}");
        }
        for text in ["0s", "169h", "604801s", "24", "tomorrow"] {
            assert_eq!(
                ServeConfig::read(&complete(&[(APPROVAL_LIFETIME, text)])).unwrap_err(),
                invalid(APPROVAL_LIFETIME, APPROVAL),
                "{text:?}"
            );
        }
    }

    #[test]
    fn governance_clients_are_read_from_their_list_and_none_are_registered_unset() {
        let unset = ServeConfig::read(&complete(&[])).unwrap();
        assert_eq!(unset.governing.clients, crate::identity::Clients::default());
        assert_eq!(unset.governing.lifetime.seconds(), 900);
        let listed = r#"[{"id": "xor-cli", "redirect_uris": ["http://127.0.0.1/callback"]}]"#;
        let lasting = (GOVERNANCE_TOKEN_LIFETIME, "5m");
        let config =
            ServeConfig::read(&complete(&[(GOVERNANCE_CLIENTS, listed), lasting])).unwrap();
        assert!(config.governing.clients.client("xor-cli").is_some());
        assert_eq!(config.governing.lifetime.seconds(), 300);
        let refused = [
            (
                GOVERNANCE_CLIENTS,
                listed.replace("xor-cli", "Xor"),
                CLIENTS,
            ),
            (
                GOVERNANCE_CLIENTS,
                listed.replace("127.0.0.1", "xor.example"),
                CLIENTS,
            ),
            (GOVERNANCE_CLIENTS, "xor-cli".to_owned(), CLIENTS),
            (GOVERNANCE_TOKEN_LIFETIME, "0s".to_owned(), TOKEN),
            (GOVERNANCE_TOKEN_LIFETIME, "2h".to_owned(), TOKEN),
        ];
        for (name, text, expected) in refused {
            let read = ServeConfig::read(&complete(&[(name, text.as_str())]));
            assert_eq!(read.unwrap_err(), invalid(name, expected), "{text}");
        }
    }

    #[test]
    fn a_platform_token_lasts_a_positive_duration_of_at_most_an_hour() {
        for (text, seconds) in [("90s", 90), ("15m", 900), ("1h", 3600), ("", 900)] {
            let config = ServeConfig::read(&complete(&[(TOKEN_LIFETIME, text)])).unwrap();
            assert_eq!(config.signing.lifetime.seconds(), seconds, "{text:?}");
        }
        for text in ["0s", "3601s", "61m", "2h", "15", "soon"] {
            assert_eq!(
                ServeConfig::read(&complete(&[(TOKEN_LIFETIME, text)])).unwrap_err(),
                invalid(TOKEN_LIFETIME, TOKEN),
                "{text:?}"
            );
        }
    }

    #[test]
    fn conductor_refuses_to_start_without_one_or_two_token_keys() {
        let two = file("two-keys", &format!("{EXAMPLE_KEY}\n{EXAMPLE_KEY}\n"));
        assert!(ServeConfig::read(&complete(&[(TOKEN_KEYS_FILE, &two)])).is_ok());
        let three = file("three-keys", &[EXAMPLE_KEY; 3].join("\n"));
        let other = file("not-pkcs8", "bm90IGEga2V5\n");
        for refused in [three, other] {
            assert_eq!(
                ServeConfig::read(&complete(&[(TOKEN_KEYS_FILE, &refused)])).unwrap_err(),
                invalid(TOKEN_KEYS_FILE, TOKEN_KEYS)
            );
        }
        let key = key_file();
        let outbound = file("outbound-key", "outbound-key\n");
        let unset = with(&[
            (DATABASE_URL, DATABASE),
            (VAULT_URL, "https://vault:8080"),
            (VAULT_KEY_FILE, key.as_str()),
            (EGRESS_URL, "https://egress:8080"),
            (EGRESS_KEY_FILE, outbound.as_str()),
            (PUBLIC_URL, "https://xor.acme.example"),
        ]);
        assert_eq!(
            ServeConfig::read(&unset).unwrap_err(),
            SettingError::Missing(TOKEN_KEYS_FILE.to_owned())
        );
        let missing = complete(&[(TOKEN_KEYS_FILE, "/nowhere/token-keys")]);
        assert!(ServeConfig::read(&missing).is_err());
        let empty = file("empty-keys", "\n");
        assert!(ServeConfig::read(&complete(&[(TOKEN_KEYS_FILE, &empty)])).is_err());
    }

    #[test]
    fn conductor_refuses_to_start_without_one_or_two_request_keys() {
        let two = file(
            "two-request-keys",
            &format!("{EXAMPLE_KEY}\n{EXAMPLE_KEY}\n"),
        );
        assert!(ServeConfig::read(&complete(&[(REQUEST_KEYS_FILE, &two)])).is_ok());
        let three = file("three-request-keys", &[EXAMPLE_KEY; 3].join("\n"));
        let public = file(
            "public-request-key",
            "MCowBQYDK2VwAyEA11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=\n",
        );
        for refused in [three, public] {
            assert_eq!(
                ServeConfig::read(&complete(&[(REQUEST_KEYS_FILE, &refused)])).unwrap_err(),
                invalid(REQUEST_KEYS_FILE, TOKEN_KEYS)
            );
        }
        let missing = complete(&[(REQUEST_KEYS_FILE, "/nowhere/request-keys")]);
        assert!(ServeConfig::read(&missing).is_err());
        let empty = file("empty-request-keys", "\n");
        assert!(ServeConfig::read(&complete(&[(REQUEST_KEYS_FILE, &empty)])).is_err());
    }

    #[test]
    fn egress_reads_a_models_answer_for_a_positive_time_of_at_most_ten_minutes() {
        for (text, seconds) in [("30s", 30), ("10m", 600), ("600s", 600), ("", 600)] {
            let config = ServeConfig::read(&complete(&[(MODEL_CALL_TIME, text)])).unwrap();
            assert_eq!(config.model_calls.seconds(), seconds, "{text:?}");
        }
        for text in ["0s", "601s", "11m", "1h", "30", "soon"] {
            assert_eq!(
                ServeConfig::read(&complete(&[(MODEL_CALL_TIME, text)])).unwrap_err(),
                invalid(MODEL_CALL_TIME, MODEL_CALL),
                "{text:?}"
            );
        }
    }

    /// What `::config` says another unit's address must be.
    fn internal(name: &str) -> SettingError {
        invalid(name, "an https URL, or an http one on the loopback")
    }

    #[test]
    fn egress_is_reached_over_https_unless_on_the_loopback() {
        for url in [
            "egress:8080",
            "ftp://egress",
            "http://",
            "http://egress:8080",
        ] {
            assert_eq!(
                ServeConfig::read(&complete(&[(EGRESS_URL, url)])).unwrap_err(),
                internal(EGRESS_URL),
                "{url}"
            );
        }
        let local = ServeConfig::read(&complete(&[(EGRESS_URL, "http://127.0.0.1:41234")]));
        assert_eq!(local.unwrap().egress_url, "http://127.0.0.1:41234");
        let without = with(&[
            (DATABASE_URL, DATABASE),
            (VAULT_URL, "https://vault:8080"),
            (VAULT_KEY_FILE, key_file().as_str()),
        ]);
        assert_eq!(
            ServeConfig::read(&without).unwrap_err(),
            SettingError::Missing(EGRESS_URL.to_owned())
        );
    }

    #[test]
    fn the_platforms_address_is_an_https_origin_or_one_on_this_machine() {
        for (url, origin) in [
            ("https://xor.acme.example/", "https://xor.acme.example"),
            (
                "https://XOR.acme.example:8443",
                "https://xor.acme.example:8443",
            ),
            ("https://xor.acme.example:443", "https://xor.acme.example"),
            ("http://localhost:41234", "http://localhost:41234"),
            ("http://127.0.0.1:41234", "http://127.0.0.1:41234"),
        ] {
            let config = ServeConfig::read(&complete(&[(PUBLIC_URL, url)])).unwrap();
            assert_eq!(config.console.address.origin(), origin, "{url}");
        }
        for url in [
            "http://xor.acme.example",
            "https://xor.acme.example/console",
            "https://xor.acme.example/?x=1",
            "https://xor.acme.example/#top",
            "https://admin@xor.acme.example",
            "xor.acme.example",
            "ftp://localhost",
        ] {
            assert_eq!(
                ServeConfig::read(&complete(&[(PUBLIC_URL, url)])).unwrap_err(),
                invalid(PUBLIC_URL, PUBLIC),
                "{url}"
            );
        }
    }

    #[test]
    fn a_session_lasts_a_positive_duration_of_at_most_twelve_hours() {
        for (text, seconds) in [("90s", 90), ("30m", 1800), ("12h", 43_200), ("", 43_200)] {
            let config = ServeConfig::read(&complete(&[(SESSION_LIFETIME, text)])).unwrap();
            assert_eq!(config.console.lifetime.seconds(), seconds, "{text:?}");
        }
        for text in [
            "0s",
            "13h",
            "43201s",
            "12",
            "h",
            "1.5h",
            "-1m",
            "1d",
            "99999999999h",
        ] {
            assert_eq!(
                ServeConfig::read(&complete(&[(SESSION_LIFETIME, text)])).unwrap_err(),
                invalid(SESSION_LIFETIME, LIFETIME),
                "{text:?}"
            );
        }
    }

    #[test]
    fn local_issuers_are_allowed_only_when_set_to_true() {
        let local = ServeConfig::read(&complete(&[(LOCAL_ISSUERS, "true")])).unwrap();
        assert_eq!(local.issuers, Issuers::Local);
        let unset = ServeConfig::read(&complete(&[(LOCAL_ISSUERS, "")])).unwrap();
        assert_eq!(unset.issuers, Issuers::Https);
        for text in ["yes", "1", "TRUE"] {
            assert!(
                ServeConfig::read(&complete(&[(LOCAL_ISSUERS, text)])).is_err(),
                "{text}"
            );
        }
        let folder = ServeConfig::read(&complete(&[(CONSOLE_DIR, "/srv/console")])).unwrap();
        assert_eq!(folder.console_dir, Some(PathBuf::from("/srv/console")));
    }

    #[test]
    fn vault_is_reached_over_https_with_a_key_from_a_file() {
        for url in ["vault:8080", "ftp://vault", "http://", "http://vault:8080"] {
            assert_eq!(
                ServeConfig::read(&complete(&[(VAULT_URL, url)])).unwrap_err(),
                internal(VAULT_URL),
                "{url}"
            );
        }
        assert!(ServeConfig::read(&complete(&[(VAULT_KEY_FILE, "/nowhere/vault-key")])).is_err());
        let without_key = with(&[(DATABASE_URL, DATABASE), (VAULT_URL, "https://vault:8080")]);
        assert_eq!(
            ServeConfig::read(&without_key).unwrap_err(),
            SettingError::Missing(VAULT_KEY_FILE.to_owned())
        );
    }

    #[test]
    fn the_internal_listener_serves_tls_from_its_files_trusting_the_authority_file() {
        let folder = std::env::temp_dir().display().to_string();
        for name in [TLS_CERT_FILE, TLS_KEY_FILE, CA_FILE] {
            for path in ["/nowhere/file", "", folder.as_str()] {
                assert_eq!(
                    ServeConfig::read(&complete(&[(name, path)])).unwrap_err(),
                    invalid(name, "the path of a file that exists"),
                    "{name} {path}"
                );
            }
        }
    }

    #[test]
    fn each_caller_s_key_and_the_key_to_egress_come_from_files_of_their_own() {
        for name in [EGRESS_KEY_FILE, SANDBOX_KEY_FILE, RECORD_KEY_FILE] {
            assert_eq!(
                ServeConfig::read(&complete(&[(name, "/nowhere/key")])).unwrap_err(),
                invalid(name, "the path of a readable file"),
                "{name}"
            );
            let empty = file("empty-key", "\n");
            assert!(
                ServeConfig::read(&complete(&[(name, &empty)])).is_err(),
                "{name}"
            );
        }
        let sandbox = file("sandbox-key", "sandbox-key\n");
        assert_eq!(
            ServeConfig::read(&complete(&[(RECORD_KEY_FILE, &sandbox)])).unwrap_err(),
            invalid(RECORD_KEY_FILE, OWN_KEY)
        );
        let config = ServeConfig::read(&complete(&[])).unwrap();
        assert_eq!(config.outbound_key, "outbound-key");
        let shown = format!("{config:?}");
        for key in ["outbound-key", "sandbox-key", "record-key"] {
            assert!(!shown.contains(key), "{key}");
        }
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
        for unverified in ["postgres://xor@db/x", "postgres://xor@db/x?sslmode=require"] {
            assert!(
                ServeConfig::read(&complete(&[(DATABASE_URL, unverified)])).is_err(),
                "{unverified}"
            );
            let migration = with(&[(MIGRATION_DATABASE_URL, unverified)]);
            assert!(migration_database_url(&migration).is_err(), "{unverified}");
            let application = with(&[(DATABASE_URL, unverified)]);
            assert!(
                application_database_url(&application).is_err(),
                "{unverified}"
            );
        }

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
