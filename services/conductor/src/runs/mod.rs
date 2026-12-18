//! Runs of tool calls: what was asked, the one exact call each may make, handing them out once,
//! and how each ended. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::http::{internal_router, platform_router};
pub use adapters::postgres::PgRuns;
pub use application::{call_of, fail, queue, running_call};
pub use domain::RunCall;
