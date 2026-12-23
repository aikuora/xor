//! Action governance: the Grants a project admin approves, one per tool and endpoint with the
//! values a version declares, their revocations, approvals of exact effects, each shown in an
//! interface tree, answered once by the person who asked, and expired past its lifetime, and the
//! review setting, which holds who may approve a version's changes. Its public interface is what
//! this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

#[cfg(test)]
mod tests;

pub use adapters::console::router as governance_router;
pub use adapters::http::router as platform_router;
pub use adapters::postgres::{PgGovernance, approvals_of, endpoint_of};
pub use adapters::sweep::serve_expiry;
pub use application::{
    Called, ChangesRefusal, DecideError, Opened, Opening, ReviewError, approval_answer,
    approve_changes, approved, called, cancel_approvals, decide, open_approval, record_opened,
    set_review, tools_through, version_review,
};
pub use domain::{
    ApprovalLifetime, ApprovalState, Approved, Decided, Effect, Endpoint, Method, Newest, Passing,
    Review, ReviewRefusal, Scope, Standing, TOOL_NAME_MAX, ToolName, Use,
};
