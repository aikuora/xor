//! Action governance: the Grants a project admin approves, one per tool and endpoint with the
//! values a version declares, their revocations, and approvals of exact effects. Its public
//! interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

#[cfg(test)]
mod tests;

pub use adapters::http::router as platform_router;
pub use adapters::postgres::{PgGovernance, endpoint as endpoint_of_row};
pub use application::{
    ChangesRefusal, DecideError, approve_changes, approved, decide, open_approval, standing,
};
pub use domain::{
    Approved, Effect, Endpoint, Grant, Method, Newest, Scope, Standing, TOOL_NAME_MAX, ToolName,
    Use,
};
