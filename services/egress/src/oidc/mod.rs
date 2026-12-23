//! OIDC: what `conductor` needs from a project's trusted providers, each one's key set and, for one
//! a project admin signs in through, its authorization endpoint, and code exchanges with the
//! project's client secret, every provider reached only at the base URL the operator configured
//! for its issuer, and a key set the operator placed at another origin only there. Its public
//! interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::addresses::{Reach, providers};
pub use adapters::clock::SystemClock;
pub use adapters::http::{OidcPorts, router};
pub use adapters::providers::ProviderLinks;
pub use adapters::vault::VaultSecrets;
pub use application::{Oidc, Ports};
/// The moment a clock gives, which only a test's own clock makes.
#[cfg(test)]
pub use domain::Moment;
pub use domain::Providers;
pub use ports::Clock;
