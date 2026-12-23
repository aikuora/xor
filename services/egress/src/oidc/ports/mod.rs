//! What the OIDC requests need: each provider, reached only at its configured base URL and key set
//! origin, `vault`'s client secrets, and a clock, kept apart so the domain never reads the time.

use std::future::Future;

use serde_json::{Map, Value};

use super::domain::{ClientSecret, Discovery, Grant, KeySet, Moment, Provider};

/// Why a port could not do its part. It carries no detail, so nothing a port saw, a client secret
/// among it, can reach an answer or an error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortError {
    /// It answered, and said no.
    Refused,
    /// It could not be reached, or its answer could not be read.
    Unavailable,
}

/// The trusted providers, each reached only at the base URL the operator configured for it, and
/// its key set at the origin the operator configured for it, when there is one.
pub trait ProviderSites: Send + Sync {
    /// The provider's discovery document.
    fn discovery(
        &self,
        provider: &Provider,
    ) -> impl Future<Output = Result<Discovery, PortError>> + Send;

    /// The key set at `path` at the provider's configured key set origin, or below its base URL
    /// when it has none.
    fn keys(
        &self,
        provider: &Provider,
        path: &str,
    ) -> impl Future<Output = Result<KeySet, PortError>> + Send;

    /// Posts `grant` to the token endpoint at `path` below the provider's base URL, and gives its
    /// token response; `Refused` when the provider refuses the grant.
    fn token(
        &self,
        provider: &Provider,
        path: &str,
        grant: &Grant,
    ) -> impl Future<Output = Result<Map<String, Value>, PortError>> + Send;
}

/// `vault`.
pub trait SecretStore: Send + Sync {
    /// The client secret of the project for the provider the signed `request` names; `Refused`
    /// when it has none.
    fn client_secret(
        &self,
        request: &str,
    ) -> impl Future<Output = Result<ClientSecret, PortError>> + Send;
}

/// The time, as a moment that only ever moves forward.
pub trait Clock: Send + Sync {
    fn now(&self) -> Moment;
}

impl Clock for Box<dyn Clock> {
    fn now(&self) -> Moment {
        self.as_ref().now()
    }
}
