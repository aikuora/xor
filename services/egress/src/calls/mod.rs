//! Calls: a run's call to its external system, built only from its request's facts and recorded
//! before it leaves, with its credential struck from the answer. Its public interface is what this
//! file re-exports, the forms a credential is struck in among it.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::conductor::ConductorRecorder;
pub use adapters::external::Connectors;
pub use adapters::http::{EgressPorts, router};
pub use adapters::vault::VaultCredentials;
pub use application::Ports;
/// Every form a credential takes when echoed back, which a model call strikes its key in too.
pub use domain::forms::forms as credential_forms;
pub use ports::PortError;
