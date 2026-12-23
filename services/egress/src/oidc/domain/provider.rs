//! A trusted OIDC provider as the operator configured it: its issuer, the base URL egress reaches
//! it at, and, for a provider whose key set is at another origin, that origin. Every address of the
//! provider egress reaches is that base URL followed by the address's path, or the configured key
//! set origin followed by the key set's path, so no address a provider publishes can send egress to
//! another host. Addresses arrive already read at the edge, so the domain compares them without
//! parsing.

use std::collections::BTreeMap;

/// Where a provider publishes its discovery document, after its issuer's path without a final `/`
/// (`OpenID` Connect Discovery, section 4).
const DISCOVERY: &str = "/.well-known/openid-configuration";

/// The scheme, host and port of an address; two addresses with the same origin are one site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// `http` or `https`.
    pub scheme: String,
    /// The host, lowercase as URLs compare it.
    pub host: String,
    /// The port, the scheme's default when the address names none.
    pub port: u16,
}

/// An http or https address read at the edge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// The whole address, as the edge wrote it back.
    pub text: String,
    pub origin: Origin,
    /// Its path, then its query when it has one.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    /// The issuer as configured, which a discovery document must name exactly.
    issuer: String,
    at: Address,
    base: Address,
    /// The origin the key set is reached at directly, for a provider believed only for its key set.
    keys: Option<Address>,
}

impl Provider {
    /// `issuer`, read as the address `at`, reached at `base`.
    #[must_use]
    pub fn new(issuer: String, at: Address, base: Address) -> Self {
        Self {
            issuer,
            at,
            base,
            keys: None,
        }
    }

    /// The same provider with its key set at the origin `keys`, which makes it believed only for
    /// its key set: no project admin signs in through it.
    #[must_use]
    pub fn with_keys(mut self, keys: Address) -> Self {
        self.keys = Some(keys);
        self
    }

    pub fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The configured base URL, the only place egress reaches this provider at.
    pub fn base(&self) -> &str {
        &self.base.text
    }

    /// The configured origin of the key set, for a provider believed only for its key set.
    pub fn keys(&self) -> Option<&str> {
        self.keys.as_ref().map(|keys| keys.text.as_str())
    }

    /// Whether `address` has the issuer's origin: the same scheme, host and port.
    pub fn same_origin(&self, address: &Address) -> bool {
        address.origin == self.at.origin
    }

    /// The path egress fetches the key set `jwks` names at the configured key set origin, when
    /// `jwks` has that origin; `None` for a provider without one, or for `jwks` at any other.
    pub fn key_set_path(&self, jwks: &Address) -> Option<String> {
        let keys = self.keys.as_ref()?;
        (jwks.origin == keys.origin).then(|| jwks.path.clone())
    }

    /// The path egress reaches `address` at below the configured base URL: the base's own path,
    /// then the address's path and query; the address's host is never used.
    pub fn path_of(&self, address: &Address) -> String {
        format!("{}{}", self.prefix(), address.path)
    }

    /// The path of the discovery document below the configured base URL.
    pub fn discovery_path(&self) -> String {
        let issuer_path = self.at.path.trim_end_matches('/');
        format!("{}{issuer_path}{DISCOVERY}", self.prefix())
    }

    fn prefix(&self) -> &str {
        self.base.path.trim_end_matches('/')
    }
}

/// Every provider egress is configured to reach, by issuer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Providers(BTreeMap<String, Provider>);

impl Providers {
    #[must_use]
    pub fn new(providers: impl IntoIterator<Item = Provider>) -> Self {
        Self(
            providers
                .into_iter()
                .map(|provider| (provider.issuer.clone(), provider))
                .collect(),
        )
    }

    pub fn iter(&self) -> impl Iterator<Item = &Provider> {
        self.0.values()
    }
}

#[cfg(test)]
pub mod testing {
    //! Addresses written by hand, as the edge reads them.

    use super::{Address, Origin};

    /// The address `https://<host><path>`, or `http` when `secure` is false, on `port`.
    #[must_use]
    pub fn address(secure: bool, host: &str, port: u16, path: &str) -> Address {
        let scheme = if secure { "https" } else { "http" };
        Address {
            text: format!("{scheme}://{host}:{port}{path}"),
            origin: Origin {
                scheme: scheme.to_owned(),
                host: host.to_owned(),
                port,
            },
            path: path.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::address;
    use super::*;

    fn provider(issuer_path: &str, base_path: &str) -> Provider {
        Provider::new(
            format!("https://accounts.example{issuer_path}"),
            address(true, "accounts.example", 443, issuer_path),
            address(false, "idp", 5556, base_path),
        )
    }

    #[test]
    fn the_same_origin_is_the_same_scheme_host_and_port() {
        let issuer = provider("/tenant", "/");
        assert!(issuer.same_origin(&address(true, "accounts.example", 443, "/token")));
        for other in [
            address(false, "accounts.example", 443, "/token"),
            address(true, "accounts.example", 8443, "/token"),
            address(true, "evil.example", 443, "/token"),
            address(true, "accounts.example.evil.example", 443, "/token"),
        ] {
            assert!(!issuer.same_origin(&other), "{}", other.text);
        }
    }

    #[test]
    fn an_address_is_reached_by_its_path_below_the_base() {
        let keys = address(true, "accounts.example", 443, "/dex/keys?v=2");
        assert_eq!(provider("/dex", "/").path_of(&keys), "/dex/keys?v=2");
        assert_eq!(
            provider("/dex", "/idp/").path_of(&keys),
            "/idp/dex/keys?v=2"
        );
    }

    #[test]
    fn a_key_set_is_fetched_by_its_path_only_at_the_configured_origin() {
        let keys = address(true, "keys.example", 443, "/");
        let split = provider("/", "/").with_keys(keys);
        assert_eq!(split.keys(), Some("https://keys.example:443/"));
        let certs = address(true, "keys.example", 443, "/oauth2/v3/certs?v=3");
        assert_eq!(
            split.key_set_path(&certs),
            Some("/oauth2/v3/certs?v=3".to_owned())
        );
        for elsewhere in [
            address(true, "accounts.example", 443, "/oauth2/v3/certs"),
            address(false, "keys.example", 443, "/oauth2/v3/certs"),
            address(true, "keys.example", 8443, "/oauth2/v3/certs"),
            address(true, "keys.example.evil.example", 443, "/oauth2/v3/certs"),
        ] {
            assert_eq!(split.key_set_path(&elsewhere), None, "{}", elsewhere.text);
        }
        let at_base = provider("/", "/");
        assert_eq!(at_base.keys(), None);
        assert_eq!(at_base.key_set_path(&certs), None);
    }

    #[test]
    fn the_discovery_document_is_below_the_issuers_path() {
        for (issuer_path, path) in [
            ("/", "/.well-known/openid-configuration"),
            ("/dex", "/dex/.well-known/openid-configuration"),
            ("/dex/", "/dex/.well-known/openid-configuration"),
        ] {
            assert_eq!(provider(issuer_path, "/").discovery_path(), path);
        }
    }

    #[test]
    fn providers_are_found_by_issuer() {
        let providers = Providers::new([provider("/a", "/"), provider("/b", "/")]);
        let issuers: Vec<&str> = providers.iter().map(Provider::issuer).collect();
        assert_eq!(
            issuers,
            ["https://accounts.example/a", "https://accounts.example/b"]
        );
    }
}
