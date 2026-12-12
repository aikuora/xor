//! Credentials: the one a connector's call needs, given only to `egress`. Its public interface is
//! what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::configured::ConfiguredCredentials;
pub use adapters::http::router;
pub use domain::Credential;
