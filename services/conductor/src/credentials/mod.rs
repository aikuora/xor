//! Connectors' credentials: whether one is live for each connector of a project, by its name, so
//! it outlives versions, who entered it and when, and its revocation. Never its bytes, which only
//! `vault` keeps, sealed in the browser for the project's key. Its public interface is what this
//! file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::console::router as platform_router;
pub use adapters::postgres::PgCredentials;
pub use application::{EntryRefusal, enter, model_key_live, revocation, revoke, standing};
