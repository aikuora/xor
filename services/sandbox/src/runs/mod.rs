//! Runs: a run handed out by `conductor`, its tool run in a fresh component instance within its
//! time and memory limits, each call it makes asked of `conductor` before it leaves, and its result
//! reported back. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::component::ComponentRuntime;
pub use adapters::conductor::{ConductorCalls, ConductorWork};
pub use adapters::egress::EgressGate;
pub use application::{Ports, run_work};
pub use domain::RUN_LIMITS;
pub use ports::Exits;
