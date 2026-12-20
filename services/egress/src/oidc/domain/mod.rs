//! A trusted provider as configured, its discovery document and the checks it passes, what is kept
//! of it and when it is asked again, and a code exchange with the project's client secret.

mod cache;
mod discovery;
mod exchange;
mod provider;

pub use cache::{Cache, KeySet, Known, Moment, Step};
pub use discovery::{Discovery, DiscoveryError, check};
pub use exchange::{ClientSecret, Exchange, Grant, token};
pub use provider::{Address, Origin, Provider, Providers};
