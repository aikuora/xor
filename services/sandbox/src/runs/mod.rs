//! Runs: the runs `conductor` hands out, as many at once as the process's bounds admit, each tool
//! run in a fresh instance of its own of the component its version's build kept, checked against
//! that component's SHA-256 and kept compiled under the project's key, within its time and memory
//! limits, each call it makes asked of `conductor` before it leaves, and each result reported as it
//! ends. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::component::ComponentRuntime;
pub use adapters::conductor::{ConductorCalls, ConductorComponents, ConductorWork};
pub use adapters::egress::EgressGate;
pub use adapters::kept::Kept;
pub use application::{Ports, Running};
pub use domain::{NoRunFits, Parallelism, RUN_LIMITS};
pub use ports::Exits;
