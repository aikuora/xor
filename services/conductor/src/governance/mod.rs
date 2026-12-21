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
pub use adapters::postgres::PgGovernance;
pub use application::{
    ChangesRefusal, DecideError, approval_of_run, approve_changes, approved, called, decide,
    open_approval, tools_through, writes,
};
pub use domain::{
    Approved, Effect, Endpoint, Grant, Method, Newest, Scope, Standing, TOOL_NAME_MAX, ToolName,
    Use,
};
