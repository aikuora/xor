//! Builds: a version's bundle compiled into the project's component with no network, and its
//! manifest read twice with nothing granted, reported to `conductor`. Its public interface is what
//! this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::compiler::{COMPILE_LIMIT, NodeCompiler};
pub use adapters::conductor::ConductorBuilds;
pub use adapters::reader::ComponentReader;
pub use application::{Ports, build_next};
