//! Credentials: whether one is live for each connector of a project, and for each declared model
//! provider, by its name, so it outlives versions, who entered it and when, and its revocation. A
//! model provider's key is live for a call only for the kind it was entered for. Never the bytes,
//! which only `vault` keeps, sealed in the browser for the project's key. Its public interface is
//! what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::console::router as governance_router;
pub use adapters::postgres::PgCredentials;
pub use application::{
    EntryRefusal, enter, enter_model, model_key, model_key_standing, revocation, revoke,
    revoke_model, standing,
};
pub use domain::CredentialState;
