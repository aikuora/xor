//! Action governance: the Grant of each tool, and approvals of exact effects. Its public interface
//! is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::http::router as platform_router;
pub use adapters::postgres::{PgGovernance, endpoint as endpoint_of_row};
pub use application::{DecideError, decide, open_approval};
pub use domain::{Endpoint, Grant, Method, TOOL_NAME_MAX, ToolName};
