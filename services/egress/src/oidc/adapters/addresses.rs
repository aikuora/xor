//! Addresses read at the edge with `link`'s URL parser, the one every connection of egress goes
//! through: each issuer and base URL the operator configures, and each endpoint a discovery
//! document names. The domain then compares them without parsing.

use std::collections::BTreeMap;

use link::Url;

use super::super::domain::{Address, Origin, Provider, Providers};

/// `url` as an address, when it is http or https with a host.
fn read(url: &Url) -> Option<Address> {
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let origin = Origin {
        scheme: url.scheme().to_owned(),
        host: url.host_str()?.to_owned(),
        port: url.port_or_known_default()?,
    };
    let query = url
        .query()
        .map_or_else(String::new, |query| format!("?{query}"));
    Some(Address {
        text: url.as_str().to_owned(),
        origin,
        path: format!("{}{query}", url.path()),
    })
}

/// `text` as an http or https address, or `None`.
#[must_use]
pub fn address(text: &str) -> Option<Address> {
    read(&Url::parse(text).ok()?)
}

/// `text` as an http or https address without a query or a fragment, which `OpenID` Connect
/// forbids in an issuer and a base URL does not need.
fn plain(text: &str) -> Option<Address> {
    let url = Url::parse(text).ok()?;
    if url.query().is_some() || url.fragment().is_some() {
        return None;
    }
    read(&url)
}

/// An issuer or a base URL the operator configured that is not one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` or its base URL is not an http or https URL without a query or fragment")]
pub struct InvalidProvider(pub String);

/// The providers of `bases`, a map of issuers to base URLs.
///
/// # Errors
///
/// The first issuer that, or whose base URL, is not valid.
pub fn providers(bases: &BTreeMap<String, String>) -> Result<Providers, InvalidProvider> {
    bases
        .iter()
        .map(|(issuer, base)| {
            let invalid = || InvalidProvider(issuer.clone());
            let at = plain(issuer).ok_or_else(invalid)?;
            let base = plain(base).ok_or_else(invalid)?;
            Ok(Provider::new(issuer.clone(), at, base))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Providers::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(text: &str) -> Origin {
        address(text).unwrap().origin
    }

    #[test]
    fn an_origin_is_the_scheme_host_and_port_as_urls_compare_them() {
        let issuer = origin("https://accounts.example/tenant");
        for same in [
            "https://accounts.example/token",
            "https://accounts.example:443/keys",
            "https://ACCOUNTS.example/other/path?x=1",
            "https://user@accounts.example/keys",
        ] {
            assert_eq!(origin(same), issuer, "{same}");
        }
        for other in [
            "http://accounts.example/token",
            "https://accounts.example:8443/token",
            "https://evil.example/token",
            "https://accounts.example.evil.example/token",
        ] {
            assert_ne!(origin(other), issuer, "{other}");
        }
    }

    #[test]
    fn only_http_and_https_addresses_are_read() {
        for refused in ["data:text/plain,keys", "file:///etc/keys", "/keys", "keys"] {
            assert!(address(refused).is_none(), "{refused}");
        }
        let keys = address("https://accounts.example/dex/keys?v=2#top").unwrap();
        assert_eq!(keys.path, "/dex/keys?v=2");
    }

    #[test]
    fn an_issuer_and_a_base_are_http_or_https_urls_without_a_query() {
        let bases = |issuer: &str, base: &str| {
            providers(&BTreeMap::from([(issuer.to_owned(), base.to_owned())]))
        };
        assert!(bases("https://accounts.example", "http://idp:5556").is_ok());
        assert!(bases("http://localhost:5556/dex", "http://dex:5556").is_ok());
        for (issuer, base) in [
            ("accounts.example", "http://idp:5556"),
            ("ftp://accounts.example", "http://idp:5556"),
            ("https://accounts.example?tenant=1", "http://idp:5556"),
            ("https://accounts.example#top", "http://idp:5556"),
            ("https://accounts.example", "file:///etc"),
            ("https://accounts.example", "idp:5556"),
            ("https://accounts.example", ""),
        ] {
            assert_eq!(
                bases(issuer, base),
                Err(InvalidProvider(issuer.to_owned())),
                "{issuer} at {base}"
            );
        }
        assert_eq!(providers(&BTreeMap::new()).unwrap().iter().count(), 0);
    }
}
