//! Tenancy: the operator's credential, the projects an operator makes, the identity providers each
//! trusts, the invitation of its first tenant admin, and the credentials that let a builder deploy
//! it for an hour. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::http::router as operation_router;
pub use adapters::postgres::PgTenancy;
pub use application::{deploy_allowed, install, tenant_admins};
