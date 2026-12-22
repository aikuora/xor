//! Model calls: a session's call to its model, recorded before it leaves, sent through rig to the
//! address of its provider's kind with the key `vault` opens for that provider, and answered line
//! by line as the model writes, the key struck from every line. Its public interface is what this
//! file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::addresses::Addresses;
pub use adapters::conductor::ConductorRecords;
pub use adapters::http::{ModelPorts, router};
pub use adapters::rig_providers::{ANSWER_LIMITS, RigProviders};
pub use adapters::vault::VaultKeys;
pub use application::{ANSWER_TIME, CallModel, Ports};
