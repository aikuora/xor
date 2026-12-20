//! Keys: each project's key pair for sealing, its private key kept only wrapped by the master key,
//! which a key service holds. The HPKE library, the key service and the store stay behind this
//! interface. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::Keys;
#[cfg(test)]
pub use adapters::hpke::seal;
pub use adapters::http::router;
pub use adapters::openbao::OpenBaoTransit;
pub use adapters::postgres::PgKeys;
pub use application::KeysError;
pub use domain::Sealing;
