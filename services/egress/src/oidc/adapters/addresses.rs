//! Addresses read at the edge with `link`'s URL parser, the one every connection of egress goes
//! through: each issuer, base URL and key set origin the operator configures, and each endpoint a
//! discovery document names. The domain then compares them without parsing.

use std::collections::BTreeMap;

use link::Url;
use serde::Deserialize;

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

/// `text` as an http or https origin: a scheme, a host and a port, with no user, path, query or
/// fragment.
fn origin(text: &str) -> Option<Address> {
    let url = Url::parse(text).ok()?;
    let bare = url.username().is_empty() && url.password().is_none() && url.path() == "/";
    if bare { plain(text) } else { None }
}

/// Where the operator has egress reach one issuer: its base URL, or its base URL and the origin
/// its key set is at.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(untagged)]
pub enum Reach {
    Base(String),
    Split(Split),
}

/// An issuer reached at `base`, whose key set is reached directly at the origin `keys`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Split {
    pub base: String,
    pub keys: String,
}

/// An issuer, a base URL or a key set origin the operator configured that is not one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "`{0}`, its base URL or its key set origin is not an http or https URL without a query or fragment, or the origin has a path"
)]
pub struct InvalidProvider(pub String);

/// The providers of `reaches`, a map of issuers to where each is reached.
///
/// # Errors
///
/// The first issuer that, or whose base URL or key set origin, is not valid.
pub fn providers(reaches: &BTreeMap<String, Reach>) -> Result<Providers, InvalidProvider> {
    reaches
        .iter()
        .map(|(issuer, reach)| {
            let invalid = || InvalidProvider(issuer.clone());
            let at = plain(issuer).ok_or_else(invalid)?;
            let provider = match reach {
                Reach::Base(base) => {
                    Provider::new(issuer.clone(), at, plain(base).ok_or_else(invalid)?)
                }
                Reach::Split(split) => {
                    let base = plain(&split.base).ok_or_else(invalid)?;
                    let keys = origin(&split.keys).ok_or_else(invalid)?;
                    Provider::new(issuer.clone(), at, base).with_keys(keys)
                }
            };
            Ok(provider)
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
            providers(&BTreeMap::from([(
                issuer.to_owned(),
                Reach::Base(base.to_owned()),
            )]))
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

    #[test]
    fn a_key_set_origin_is_an_http_or_https_origin_only() {
        let split = |keys: &str| {
            let reach = Reach::Split(Split {
                base: "https://accounts.google.com".to_owned(),
                keys: keys.to_owned(),
            });
            providers(&BTreeMap::from([(
                "https://accounts.google.com".to_owned(),
                reach,
            )]))
        };
        for keys in [
            "https://www.googleapis.com",
            "https://www.googleapis.com/",
            "http://keys:8080",
        ] {
            let providers = split(keys).unwrap();
            let provider = providers.iter().next().unwrap();
            assert!(provider.keys().is_some(), "{keys}");
        }
        for refused in [
            "https://www.googleapis.com/oauth2/v3/certs",
            "https://www.googleapis.com?v=3",
            "https://www.googleapis.com#keys",
            "https://user@www.googleapis.com",
            "ftp://www.googleapis.com",
            "www.googleapis.com",
            "",
        ] {
            assert!(split(refused).is_err(), "{refused}");
        }
    }
}
