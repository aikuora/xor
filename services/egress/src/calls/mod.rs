//! Calls: a run's call to its external system, recorded before it leaves, with its credential
//! struck from the answer. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::conductor::ConductorRecorder;
pub use adapters::external::Connectors;
pub use adapters::http::{EgressPorts, router};
pub use adapters::vault::VaultCredentials;
pub use application::Ports;
