//! A provider's discovery document and the checks it passes before egress believes it: it names
//! the configured issuer, and each endpoint egress or a person's browser uses is at the issuer's
//! origin, so a document cannot point a sign-in, or egress, at another host.

use super::provider::{Address, Provider};

/// The client authentication `OpenID` Connect assumes when a provider names none.
const BASIC: &str = "client_secret_basic";

/// The fields of a discovery document egress reads, each endpoint read at the edge: `None` when it
/// is not an http or https address.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discovery {
    pub issuer: String,
    pub authorization_endpoint: Option<Address>,
    pub token_endpoint: Option<Address>,
    pub jwks_uri: Option<Address>,
    pub token_endpoint_auth_methods_supported: Option<Vec<String>>,
}

/// How egress authenticates as the project's client at the token endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientAuth {
    /// `client_secret_basic`: the id and the secret, each form-encoded, as an HTTP Basic pair.
    Basic,
    /// `client_secret_post`: the id and the secret in the grant's form.
    Post,
}

impl ClientAuth {
    /// `client_secret_basic` when the provider lists it or lists nothing, since every provider must
    /// support it (RFC 6749, section 2.3.1), `OpenID` Connect makes it the default, and it keeps the
    /// secret out of a body a provider may log; `client_secret_post` otherwise.
    #[must_use]
    pub fn chosen(supported: Option<&[String]>) -> Self {
        match supported {
            Some(methods) if !methods.iter().any(|method| method == BASIC) => Self::Post,
            _ => Self::Basic,
        }
    }
}

/// What a believed discovery document gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    /// Where `conductor` sends a person's browser, at the issuer's origin.
    pub authorization: String,
    /// The token endpoint's path below the configured base URL.
    pub token: String,
    /// The key set's path below the configured base URL.
    pub keys: String,
    pub auth: ClientAuth,
}

/// Why a discovery document is not believed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum DiscoveryError {
    #[error("the discovery document names another issuer")]
    OtherIssuer,
    #[error("the discovery document's {0} is not an http or https URL")]
    NotUrl(&'static str),
    #[error("the discovery document's {0} is at another origin than its issuer")]
    OtherOrigin(&'static str),
}

/// The endpoints of `discovery`, once it names `provider`'s issuer exactly and each of its
/// endpoints is at the issuer's origin.
///
/// # Errors
///
/// The first check the document fails.
pub fn check<'a>(
    provider: &Provider,
    discovery: &'a Discovery,
) -> Result<Endpoints, DiscoveryError> {
    if discovery.issuer != provider.issuer() {
        return Err(DiscoveryError::OtherIssuer);
    }
    let at_origin = |field: &'static str, address: &'a Option<Address>| {
        let address = address.as_ref().ok_or(DiscoveryError::NotUrl(field))?;
        if provider.same_origin(address) {
            Ok(address)
        } else {
            Err(DiscoveryError::OtherOrigin(field))
        }
    };
    let authorization = at_origin("authorization_endpoint", &discovery.authorization_endpoint)?;
    let token = at_origin("token_endpoint", &discovery.token_endpoint)?;
    let keys = at_origin("jwks_uri", &discovery.jwks_uri)?;
    Ok(Endpoints {
        authorization: authorization.text.clone(),
        token: provider.path_of(token),
        keys: provider.path_of(keys),
        auth: ClientAuth::chosen(discovery.token_endpoint_auth_methods_supported.as_deref()),
    })
}

#[cfg(test)]
mod tests {
    use super::super::provider::testing::address;
    use super::*;

    const ISSUER: &str = "https://accounts.example:443/tenant";

    fn provider() -> Provider {
        Provider::new(
            ISSUER.to_owned(),
            address(true, "accounts.example", 443, "/tenant"),
            address(false, "idp", 5556, "/"),
        )
    }

    fn at_issuer(path: &str) -> Address {
        address(true, "accounts.example", 443, path)
    }

    fn document() -> Discovery {
        Discovery {
            issuer: ISSUER.to_owned(),
            authorization_endpoint: Some(at_issuer("/tenant/authorize")),
            token_endpoint: Some(at_issuer("/tenant/token")),
            jwks_uri: Some(at_issuer("/tenant/keys")),
            token_endpoint_auth_methods_supported: None,
        }
    }

    #[test]
    fn a_document_of_the_issuer_gives_its_endpoints_below_the_base() {
        let endpoints = check(&provider(), &document()).unwrap();
        assert_eq!(
            endpoints,
            Endpoints {
                authorization: "https://accounts.example:443/tenant/authorize".to_owned(),
                token: "/tenant/token".to_owned(),
                keys: "/tenant/keys".to_owned(),
                auth: ClientAuth::Basic,
            }
        );
    }

    #[test]
    fn a_document_naming_another_issuer_is_refused() {
        for issuer in [
            "https://accounts.example:443/other",
            "https://accounts.example:443/tenant/",
            "https://evil.example:443/tenant",
        ] {
            let mut other = document();
            other.issuer = issuer.to_owned();
            assert_eq!(
                check(&provider(), &other),
                Err(DiscoveryError::OtherIssuer),
                "{issuer}"
            );
        }
    }

    #[test]
    fn a_document_naming_an_endpoint_at_another_origin_is_refused() {
        type Field = fn(&mut Discovery) -> &mut Option<Address>;
        let fields: [(&str, Field); 3] = [
            ("authorization_endpoint", |found| {
                &mut found.authorization_endpoint
            }),
            ("token_endpoint", |found| &mut found.token_endpoint),
            ("jwks_uri", |found| &mut found.jwks_uri),
        ];
        for (name, field) in fields {
            for elsewhere in [
                address(true, "evil.example", 443, "/tenant/keys"),
                address(false, "accounts.example", 443, "/tenant/keys"),
                address(true, "accounts.example", 8443, "/tenant/keys"),
                address(false, "169.254.169.254", 80, "/latest/meta-data"),
            ] {
                let mut other = document();
                *field(&mut other) = Some(elsewhere.clone());
                assert_eq!(
                    check(&provider(), &other),
                    Err(DiscoveryError::OtherOrigin(name)),
                    "{name} at {}",
                    elsewhere.text
                );
            }
            let mut broken = document();
            *field(&mut broken) = None;
            assert_eq!(
                check(&provider(), &broken),
                Err(DiscoveryError::NotUrl(name))
            );
        }
    }

    #[test]
    fn basic_is_chosen_unless_the_provider_lists_methods_without_it() {
        let methods = |names: &[&str]| -> Vec<String> {
            names.iter().map(|name| (*name).to_owned()).collect()
        };
        assert_eq!(ClientAuth::chosen(None), ClientAuth::Basic);
        let both = methods(&["client_secret_post", "client_secret_basic"]);
        assert_eq!(ClientAuth::chosen(Some(&both)), ClientAuth::Basic);
        let post = methods(&["client_secret_post"]);
        assert_eq!(ClientAuth::chosen(Some(&post)), ClientAuth::Post);
        let neither = methods(&["private_key_jwt"]);
        assert_eq!(ClientAuth::chosen(Some(&neither)), ClientAuth::Post);
    }
}
