//! Traces: a project's newest agent sessions and each session's trace, read through the operation
//! API with the operator credential, never their content. Its public interface is what this file
//! re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::operation::OperationApi;
pub use application::{Ports, Target, sessions, trace};
pub use domain::{MOST_SESSIONS, SessionId, listed, traced};
