//! Credentials: each project's sealed credentials, stored only once they open for their entry and
//! kept only sealed, and the one credential a call or a code exchange needs, opened only for
//! `egress`. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::configured::ConfiguredCredentials;
pub use adapters::http::router;
pub use adapters::postgres::PgSealed;
pub use domain::Credential;
